/** A workbench action offered by the command palette. */
export interface WorkbenchCommand {
  /** Stable identifier. */
  id: string;
  /** Label shown in the list (already localized). */
  title: string;
  /** Shortcut hint shown on the right. */
  hint?: string;
  /** Extra search terms that are not shown. */
  keywords?: string;
  /** Runs the command; the palette closes afterwards. */
  run: () => void;
}

/**
 * Commands contributed by the workbench shell. Keeping them in a registry
 * lets future panes (review queue, follow mode) add actions without editing
 * the palette itself.
 */
class CommandRegistry {
  commands = $state<WorkbenchCommand[]>([]);
  private readonly owners = new Map<string, WorkbenchCommand[]>();

  /** Replaces the command list contributed by one owner. */
  register(owner: string, commands: WorkbenchCommand[]): void {
    this.owners.set(owner, commands);
    this.flush();
  }

  /** Removes an owner's commands (when its scope unmounts). */
  unregister(owner: string): void {
    if (!this.owners.delete(owner)) return;
    this.flush();
  }

  private flush(): void {
    this.commands = [...this.owners.values()].flat();
  }
}

export const commandRegistry = new CommandRegistry();
