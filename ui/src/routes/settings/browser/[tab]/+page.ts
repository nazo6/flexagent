import { error } from "@sveltejs/kit";
import { m } from "#lib/paraglide/messages.js";
import { isBrowserTab } from "#lib/settings-routes.ts";
import type { PageLoad } from "./$types";

export const load: PageLoad = ({ params }) => {
  if (!isBrowserTab(params.tab)) {
    error(404, m.error_not_found());
  }
  return { tab: params.tab };
};
