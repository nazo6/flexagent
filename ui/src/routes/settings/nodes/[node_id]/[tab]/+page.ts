import { error } from "@sveltejs/kit";
import { m } from "#lib/paraglide/messages.js";
import { isNodeTab } from "#lib/settings-routes.ts";
import type { PageLoad } from "./$types";

export const load: PageLoad = ({ params }) => {
  if (!isNodeTab(params.tab)) {
    error(404, m.error_not_found());
  }
  return { nodeId: params.node_id, tab: params.tab };
};
