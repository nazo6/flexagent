import type { NodeSummary, SessionSummary } from "#lib/generated/bindings.ts";

/** Workspace metadata shared by every pane in one workbench. */
export interface WorkspaceViewData {
  projectName: string | null;
  projectId: string | null;
  nodeId: string;
  localPath: string;
  branch: string | null;
  node: NodeSummary | null;
  sessions: SessionSummary[];
  onNewSession: () => void;
  onOpenSession: (sessionId: string) => void;
}
