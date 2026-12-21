/**
 * Context handed to a plugin iframe when it is mounted by the host.
 *
 * Panel views have no session context (`null`); Generative UI chat blocks
 * carry the enclosing session ID and the fenced block source.
 */

export interface PluginChatBlockContext {
  /** Fence info language (for example `ui`). */
  language: string;
  /** Text inside the fenced code block. */
  source: string;
  /** Title shown above the embedded block. */
  title: string;
}

export interface PluginFrameContext {
  /** Enclosing chat session ID. */
  sessionId: string;
  /** Present when the iframe renders a chat timeline block. */
  chatBlock?: PluginChatBlockContext;
}
