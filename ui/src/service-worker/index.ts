/// <reference types="@sveltejs/kit" />
/// <reference no-default-lib="true" />
/// <reference lib="esnext" />
/// <reference lib="webworker" />

/**
 * FlexAgent PWA Service Worker.
 *
 * - **App Shell cache**: caches build artifacts and static files from
 *   `$service-worker`, so the UI can start offline or on an unstable mobile
 *   connection (navigation is network-first, so development HMR is unaffected).
 * - **Web Push receive**: shows VAPID notifications from the hub and,
 *   from the notification banner's `[Approve]` / `[Reject]`, calls
 *   `POST /api/v1/sessions/:id/permissions/:req_id/respond` directly (approval
 *   completes without opening the app).
 */

import { version } from "$app/env";
import { m } from "#lib/paraglide/messages.js";
import { assets, immutable } from "$app/manifest";
import { urlBase64ToUint8Array } from "#lib/push-keys.ts";
import { sessionWorkspaceRoute } from "#lib/workbench/route.ts";

declare const self: ServiceWorkerGlobalScope;

/** Payload corresponding to the server's `PushNotificationPayload`. */
interface PushPayload {
  title: string;
  body: string;
  session_id: string;
  request_id: string;
  tag: string;
  allow_option_id: string | null;
  reject_option_id: string | null;
}

declare global {
  interface NotificationAction {
    action: string;
    title: string;
    icon?: string;
  }

  interface NotificationOptions {
    actions?: NotificationAction[];
  }
}

const CACHE_NAME = `fxg-${version}`;
const APP_SHELL = [...immutable.map((a) => a.path), ...assets.map((a) => a.path)];

self.addEventListener("install", (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE_NAME);
      // Cache each asset independently: one missing file must not abort the
      // whole service-worker install (and leave the old worker active forever).
      await Promise.allSettled(APP_SHELL.map((path) => cache.add(path)));
      // Preserve the SPA fallback (adapter-static's index.html)
      try {
        await cache.add("/index.html");
      } catch {
        /* Ignore if it does not exist, e.g. in development builds */
      }
      await self.skipWaiting();
    })(),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      const keys = await caches.keys();
      // Keep the current cache and the previous one: an open tab may lazy-load
      // a chunk from the previous build after this worker activates.
      const fxgKeys = keys.filter((key) => key.startsWith("fxg-")).sort();
      const keep = new Set([CACHE_NAME, ...fxgKeys.slice(-2)]);
      await Promise.all(keys.filter((key) => !keep.has(key)).map((key) => caches.delete(key)));
      await self.clients.claim();
    })(),
  );
});

self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin) return;
  // Always send API / WS to the network (never offline-cache them)
  if (url.pathname.startsWith("/api/")) return;
  if (event.request.method !== "GET") return;

  if (event.request.mode === "navigate") {
    event.respondWith(
      (async () => {
        try {
          return await fetch(event.request);
        } catch {
          const cache = await caches.open(CACHE_NAME);
          return (await cache.match("/index.html")) ?? Response.error();
        }
      })(),
    );
    return;
  }

  event.respondWith(
    (async () => {
      const cache = await caches.open(CACHE_NAME);
      const cached = await cache.match(event.request);
      if (cached) return cached;
      return fetch(event.request);
    })(),
  );
});

// ----------------------------------------------------------------------
// Web Push
// ----------------------------------------------------------------------

self.addEventListener("push", (event) => {
  const data = event.data;
  if (!data) return;
  let payload: PushPayload;
  try {
    payload = data.json() as PushPayload;
  } catch {
    return;
  }

  const actions: NotificationAction[] = [];
  if (payload.allow_option_id) actions.push({ action: "approve", title: m.push_action_approve() });
  if (payload.reject_option_id) actions.push({ action: "reject", title: m.push_action_reject() });

  event.waitUntil(
    self.registration.showNotification(payload.title, {
      body: payload.body,
      tag: payload.tag,
      icon: "/icon-192.png",
      badge: "/icon-192.png",
      data: payload,
      actions,
      // Only approvals/questions that need an action stay on screen. A sticky
      // "turn complete" notification is not how a native chat app behaves.
      requireInteraction: actions.length > 0,
    }),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const payload = event.notification.data as PushPayload | undefined;
  const action = event.action;

  if (
    payload &&
    (action === "approve" || action === "reject") &&
    payload.session_id !== "" &&
    payload.request_id !== ""
  ) {
    const optionId = action === "approve" ? payload.allow_option_id : payload.reject_option_id;
    if (optionId) {
      event.waitUntil(respondToPermission(payload, optionId));
      return;
    }
  }

  event.waitUntil(openApp(payload?.session_id));
});

/** Respond to a permission from the notification banner (calls the API directly with Cookie auth). */
async function respondToPermission(payload: PushPayload, optionId: string): Promise<void> {
  const url =
    `/api/v1/sessions/${encodeURIComponent(payload.session_id)}` +
    `/permissions/${encodeURIComponent(payload.request_id)}/respond`;
  try {
    const response = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        selected_option_id: optionId,
        always: false,
        resolved_by: "android_push",
      }),
      credentials: "same-origin",
    });
    if (response.ok || response.status === 409) {
      // 409 = ALREADY_RESOLVED (idempotent: another client resolved it) is a success
      await self.registration.showNotification(m.push_approval_sent_title(), {
        body: payload.body,
        tag: payload.tag,
        icon: "/icon-192.png",
        silent: true,
      });
      return;
    }
    await showFailure(payload, m.push_response_failed({ status: response.status }));
  } catch {
    await showFailure(payload, m.push_network_unreachable());
  }
}

async function showFailure(payload: PushPayload, message: string): Promise<void> {
  await self.registration.showNotification(m.push_approval_failed_title(), {
    body: message,
    tag: payload.tag,
    icon: "/icon-192.png",
    data: payload,
    actions: [
      ...(payload.allow_option_id ? [{ action: "approve", title: m.push_action_approve() }] : []),
      ...(payload.reject_option_id ? [{ action: "reject", title: m.push_action_reject() }] : []),
    ],
  });
}

/** Resolves a notification's session to its project-rooted workspace URL. */
async function sessionTarget(sessionId: string): Promise<string> {
  try {
    const response = await fetch(`/api/v1/sessions/${encodeURIComponent(sessionId)}`, {
      credentials: "same-origin",
    });
    if (!response.ok) return "/projects";
    const detail = (await response.json()) as {
      session: {
        session_id: string;
        project_id: string;
        node_id: string;
        local_path: string;
      };
    };
    return sessionWorkspaceRoute(detail.session);
  } catch {
    // A notification tap while the hub is unreachable should still open the app.
    return "/projects";
  }
}

/** Focus an existing app window, or open a new one. */
async function openApp(sessionId: string | undefined): Promise<void> {
  const target = sessionId ? await sessionTarget(sessionId) : "/projects";
  const windows = await self.clients.matchAll({
    type: "window",
    includeUncontrolled: true,
  });
  for (const client of windows) {
    if (new URL(client.url).origin === self.location.origin) {
      await client.focus();
      if (sessionId !== undefined) {
        try {
          await client.navigate(target);
        } catch (error) {
          console.error("[fxg] failed to navigate the app window", error);
        }
      }
      return;
    }
  }
  await self.clients.openWindow(target);
}

/** Re-subscribe and re-register with the server when the subscription expires (best effort). */
self.addEventListener("pushsubscriptionchange", (event) => {
  event.waitUntil(
    (async () => {
      try {
        const info = await fetch("/api/v1/system/info", {
          credentials: "same-origin",
        });
        if (!info.ok) {
          console.error("[fxg] failed to load system info for push re-subscription", info.status);
          return;
        }
        const body = (await info.json()) as { vapid_public_key: string | null };
        if (!body.vapid_public_key) {
          console.error("[fxg] VAPID public key is not available");
          return;
        }
        const applicationServerKey = urlBase64ToUint8Array(body.vapid_public_key);
        const oldSubscription = (event as { oldSubscription?: PushSubscription }).oldSubscription;
        if (oldSubscription !== undefined) {
          try {
            await oldSubscription.unsubscribe();
          } catch (error) {
            console.error("[fxg] failed to unsubscribe the old push subscription", error);
          }
        }
        const existing = await self.registration.pushManager.getSubscription();
        const subscription =
          existing ??
          (await self.registration.pushManager.subscribe({
            userVisibleOnly: true,
            applicationServerKey,
          }));
        const keys = subscription.toJSON().keys ?? {};
        if (!keys.p256dh || !keys.auth) {
          console.error("[fxg] push subscription has no encryption keys");
          return;
        }
        const response = await fetch("/api/v1/push/subscribe", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          credentials: "same-origin",
          body: JSON.stringify({
            endpoint: subscription.endpoint,
            p256dh: keys.p256dh,
            auth: keys.auth,
            device_name: self.navigator.userAgent,
          }),
        });
        if (!response.ok) {
          throw new Error(`push subscribe failed: ${response.status}`);
        }
      } catch (error) {
        console.error("[fxg] push re-subscription failed", error);
      }
    })(),
  );
});
