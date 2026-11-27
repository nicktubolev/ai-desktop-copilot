import { describe, expect, it } from "vitest";
import type { TurnAttempt } from "./bindings";
import { reduceStreaming, type Streaming } from "./streaming";

const inFlight: Streaming = { attemptId: "a1", conversationId: "c1", text: "Hel" };

describe("reduceStreaming", () => {
  it("appends deltas for the active attempt", () => {
    expect(reduceStreaming(inFlight, "a1", { type: "delta", text: "lo" })?.text).toBe("Hello");
  });

  it("ignores events from another attempt", () => {
    expect(reduceStreaming(inFlight, "other", { type: "delta", text: "x" })).toBe(inFlight);
  });

  it("clears the in-flight reply when the attempt finishes", () => {
    const attempt = { id: "a1", state: "completed" } as TurnAttempt;
    expect(reduceStreaming(inFlight, "a1", { type: "finished", attempt, assistantMessage: null })).toBeNull();
  });
});
