/**
 * App-level "New session" launcher.
 *
 * Starting a session is an action inside the current workspace, not a separate
 * page. Callers pass the workspace context they already know; the dialog lets
 * the user change project, node, path, agent and mode before starting.
 */

export interface NewSessionLaunchParams {
  project?: string;
  node?: string;
  path?: string;
  agent?: string;
  forkSession?: string;
  forkUpTo?: number | null;
}

class SessionLauncherStore {
  open = $state(false);
  params = $state<NewSessionLaunchParams>({});

  launch(params: NewSessionLaunchParams = {}): void {
    this.params = params;
    this.open = true;
  }

  close(): void {
    this.open = false;
  }
}

export const sessionLauncher = new SessionLauncherStore();
