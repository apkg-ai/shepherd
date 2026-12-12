import type { Event as ChangeEvent } from "../api/generated/model/event";

/**
 * Stands in for the browser's EventSource: it opens on the next microtask unless `autoOpen` is off,
 * and tests drive frames and failures. A closed source ignores everything, as the browser's does.
 */
export class FakeEventSource extends EventTarget {
  static instances: FakeEventSource[] = [];
  static autoOpen = true;

  readonly url: string;
  readyState = 0;
  onopen: ((event: Event) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;

  constructor(url: string | URL) {
    super();
    this.url = String(url);
    FakeEventSource.instances.push(this);
    if (FakeEventSource.autoOpen) queueMicrotask(() => this.open());
  }

  static latest(): FakeEventSource {
    const source = FakeEventSource.instances.at(-1);
    if (!source) throw new Error("no EventSource was opened");
    return source;
  }

  static reset() {
    FakeEventSource.instances = [];
    FakeEventSource.autoOpen = true;
  }

  get closed() {
    return this.readyState === 2;
  }

  open() {
    if (this.closed) return;
    this.readyState = 1;
    this.onopen?.(new Event("open"));
  }

  send(type: string, data: string, lastEventId = "") {
    if (this.closed) return;
    this.dispatchEvent(new MessageEvent(type, { data, lastEventId }));
  }

  /** A committed change frame, as the server writes it. */
  change(event: ChangeEvent) {
    this.send("change", JSON.stringify(event), event.id);
  }

  fail() {
    if (this.closed) return;
    this.onerror?.(new Event("error"));
  }

  close() {
    this.readyState = 2;
  }
}
