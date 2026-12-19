/**
 * Latest-wins guard for overlapping async requests.
 *
 * A loader that can be re-triggered (typing, switching a target, changing a
 * tab) must not let an older response overwrite the newer selection. Call
 * `begin()` before awaiting and check `isCurrent()` before publishing state or
 * errors; each call invalidates all earlier tokens.
 */
export interface RequestToken {
  /** Whether this request is still the newest one in its group. */
  isCurrent(): boolean;
}

export class LatestRequest {
  #generation = 0;

  /** Starts a new request and invalidates every earlier one. */
  begin(): RequestToken {
    const generation = ++this.#generation;
    return {
      isCurrent: () => generation === this.#generation,
    };
  }

  /** Invalidates in-flight requests without starting another. */
  cancel(): void {
    this.#generation += 1;
  }
}
