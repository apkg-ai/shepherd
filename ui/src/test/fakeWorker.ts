import { layoutPositions } from "../lib/dagreLayout";
import type { LayoutRequest } from "../lib/dagreLayout.worker";

/** Stands in for the layout worker: requests wait until a test calls respond() or fail(). */
export class FakeWorker {
  static instances: FakeWorker[] = [];
  posted: LayoutRequest[] = [];
  terminated = false;
  private onMessage: Array<(event: MessageEvent) => void> = [];
  private onError: Array<() => void> = [];

  readonly url: URL;
  readonly options: WorkerOptions;

  constructor(url: URL, options: WorkerOptions) {
    this.url = url;
    this.options = options;
    FakeWorker.instances.push(this);
  }

  addEventListener(type: "message" | "error", listener: (event: MessageEvent) => void) {
    (type === "message" ? this.onMessage : this.onError).push(listener as () => void);
  }

  postMessage(request: LayoutRequest) {
    this.posted.push(request);
  }

  terminate() {
    this.terminated = true;
  }

  respond() {
    for (const { id, boxes, edges } of this.posted.splice(0)) {
      const data = { id, positions: layoutPositions(boxes, edges) };
      for (const listener of this.onMessage) listener(new MessageEvent("message", { data }));
    }
  }

  fail() {
    for (const listener of this.onError) listener();
  }
}
