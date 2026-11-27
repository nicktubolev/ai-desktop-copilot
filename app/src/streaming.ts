import type { TurnEvent } from "./bindings";

export type Streaming = { attemptId: string; conversationId: string; text: string };

/** Applies one turn event to the in-flight reply; events from other attempts are ignored. */
export function reduceStreaming(streaming: Streaming | null, attemptId: string, event: TurnEvent): Streaming | null {
  if (streaming?.attemptId !== attemptId) return streaming;
  if (event.type === "finished") return null;
  return { ...streaming, text: streaming.text + event.text };
}
