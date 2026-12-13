/** A line-delimited JSON-RPC client for one real `shepherd-mcp` process. */
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { createInterface } from "node:readline";

export type Json = any;

const PATIENCE_MS = 30_000;

function within<T>(promise: Promise<T>, what: string): Promise<T> {
  let timer: NodeJS.Timeout | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(
      () => reject(new Error(`${what}: no answer within ${PATIENCE_MS} ms`)),
      PATIENCE_MS,
    );
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

export class McpSession {
  private readonly child: ChildProcessWithoutNullStreams;
  private readonly lines: AsyncIterator<string>;
  private stderr = "";
  private nextId = 0;

  private constructor(child: ChildProcessWithoutNullStreams) {
    this.child = child;
    this.lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    child.stderr.on("data", (chunk: Buffer) => {
      this.stderr += chunk.toString();
    });
  }

  /** Spawns the adapter and completes the 2025-11-25 `initialize` handshake. */
  static async start(bin: string, url: string, tokenFile: string): Promise<McpSession> {
    const session = new McpSession(spawn(bin, ["--url", url, "--token-file", tokenFile]));
    try {
      await session.request("initialize", {
        protocolVersion: "2025-11-25",
        capabilities: {},
        clientInfo: { name: "v1-agent-workflow", version: "0" },
      });
    } catch (err) {
      await session.kill();
      throw err;
    }
    session.send({ jsonrpc: "2.0", method: "notifications/initialized", params: {} });
    return session;
  }

  private send(frame: Json): void {
    this.child.stdin.write(`${JSON.stringify(frame)}\n`);
  }

  private async request(method: string, params: Json): Promise<Json> {
    const id = ++this.nextId;
    this.send({ jsonrpc: "2.0", id, method, params });
    const next = await within(this.lines.next(), method);
    if (next.done) {
      throw new Error(`shepherd-mcp closed stdout before answering ${method}: ${this.stderr}`);
    }
    const frame = JSON.parse(next.value);
    if (frame.id !== id || frame.error) {
      throw new Error(`${method}: unexpected frame ${next.value}`);
    }
    return frame.result;
  }

  async toolNames(): Promise<string[]> {
    const listed = await this.request("tools/list", {});
    return listed.tools.map((tool: Json) => tool.name);
  }

  /** The REST response of a successful tool call; a tool error throws with its Problem. */
  async ok(name: string, args: Json): Promise<Json> {
    const result = await this.request("tools/call", { name, arguments: args });
    if (result.isError) {
      throw new Error(`${name} failed: ${JSON.stringify(result.structuredContent)}`);
    }
    return result.structuredContent;
  }

  /** The Problem of a tool call that must fail; a success throws with its result. */
  async refused(name: string, args: Json): Promise<Json> {
    const result = await this.request("tools/call", { name, arguments: args });
    if (!result.isError) {
      throw new Error(
        `${name} succeeded but must fail: ${JSON.stringify(result.structuredContent)}`,
      );
    }
    return result.structuredContent;
  }

  /** Closes stdin and waits for the adapter's own exit; kills it if it does not stop. */
  async close(): Promise<number | null> {
    if (this.child.exitCode !== null) {
      return this.child.exitCode;
    }
    const exited = new Promise<number | null>((resolve) => this.child.once("exit", resolve));
    this.child.stdin.end();
    try {
      return await within(exited, "shepherd-mcp exit");
    } finally {
      await this.kill();
    }
  }

  /** Kills the adapter if it is still running and waits until it has exited. */
  private async kill(): Promise<void> {
    if (this.child.exitCode !== null || this.child.signalCode !== null) {
      return;
    }
    const exited = new Promise((resolve) => this.child.once("exit", resolve));
    this.child.kill();
    await exited;
  }
}
