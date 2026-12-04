// Microphone capture for offline voice commands (Full build).
// Records mono audio in the webview, then converts it to what whisper.cpp
// wants: 16 kHz, 16-bit little-endian PCM, base64-encoded for the IPC call.
// Nothing leaves the computer — the bytes go straight to the Rust side.

export interface Recording {
  /** Stop and return base64 PCM16 @16 kHz (mono). */
  stop(): Promise<string>;
  /** Stop and throw the audio away. */
  cancel(): void;
  /** Seconds recorded so far. */
  seconds(): number;
}

export function micSupported(): boolean {
  return typeof navigator !== "undefined" && !!navigator.mediaDevices?.getUserMedia && typeof AudioContext !== "undefined";
}

export async function startRecording(): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
  });
  const ctx = new AudioContext();
  // Created after awaits (permission prompt), so autoplay rules may start it suspended.
  if (ctx.state === "suspended") await ctx.resume().catch(() => {});
  const src = ctx.createMediaStreamSource(stream);
  // ScriptProcessor is deprecated but works everywhere (WKWebView, WebView2)
  // without shipping a separate worklet file.
  const proc = ctx.createScriptProcessor(4096, 1, 1);
  const chunks: Float32Array[] = [];
  let n = 0;
  proc.onaudioprocess = (e) => {
    const d = e.inputBuffer.getChannelData(0);
    chunks.push(new Float32Array(d));
    n += d.length;
  };
  src.connect(proc);
  proc.connect(ctx.destination);
  const rate = ctx.sampleRate;

  const close = () => {
    proc.disconnect();
    src.disconnect();
    stream.getTracks().forEach((t) => t.stop());
    void ctx.close();
  };
  return {
    seconds: () => n / rate,
    cancel: close,
    async stop() {
      close();
      const all = new Float32Array(n);
      let o = 0;
      for (const c of chunks) {
        all.set(c, o);
        o += c.length;
      }
      return pcm16Base64(resample(all, rate, 16000));
    },
  };
}

/** Box-filter + linear resample (enough for speech; avoids aliasing at 44.1/48 kHz → 16 kHz). */
export function resample(x: Float32Array, from: number, to: number): Float32Array {
  if (from === to) return x;
  const ratio = from / to;
  const out = new Float32Array(Math.floor(x.length / ratio));
  const half = Math.max(0, Math.floor(ratio / 2));
  for (let i = 0; i < out.length; i++) {
    const c = i * ratio;
    const i0 = Math.floor(c);
    let s = 0;
    let k = 0;
    for (let j = i0 - half; j <= i0 + half; j++) {
      if (j >= 0 && j < x.length) {
        s += x[j];
        k++;
      }
    }
    out[i] = k ? s / k : 0;
  }
  return out;
}

export function pcm16Base64(x: Float32Array): string {
  const buf = new Uint8Array(x.length * 2);
  const dv = new DataView(buf.buffer);
  for (let i = 0; i < x.length; i++) {
    const v = Math.max(-1, Math.min(1, x[i]));
    dv.setInt16(i * 2, v < 0 ? v * 32768 : v * 32767, true);
  }
  let bin = "";
  for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return btoa(bin);
}

/** Long recording (lectures, meetings): every `everyMs` the new audio is
 *  resampled to 16 kHz PCM16 and handed to `onChunk` (sent to disk by the
 *  Rust side), so memory stays small however long it runs. */
export interface LiveRecording {
  stop(): Promise<void>;
  seconds(): number;
  /** 0..1 loudness of the last block, for a level meter. */
  level(): number;
  pause(on: boolean): void;
}

export async function startStreaming(onChunk: (b64: string) => Promise<unknown> | void, everyMs = 4000): Promise<LiveRecording> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: false, noiseSuppression: true, autoGainControl: true },
  });
  const ctx = new AudioContext();
  if (ctx.state === "suspended") await ctx.resume().catch(() => {});
  const src = ctx.createMediaStreamSource(stream);
  const proc = ctx.createScriptProcessor(4096, 1, 1);
  const rate = ctx.sampleRate;
  let pending: Float32Array[] = [];
  let total = 0;
  let lvl = 0;
  let paused = false;
  proc.onaudioprocess = (e) => {
    const d = e.inputBuffer.getChannelData(0);
    let s = 0;
    for (let i = 0; i < d.length; i += 4) s += d[i] * d[i];
    lvl = Math.min(1, Math.sqrt(s / (d.length / 4)) * 4);
    if (paused) return;
    pending.push(new Float32Array(d));
    total += d.length;
  };
  src.connect(proc);
  proc.connect(ctx.destination);
  let chain: Promise<unknown> = Promise.resolve();
  const flush = () => {
    if (!pending.length) return chain;
    const n = pending.reduce((a, c) => a + c.length, 0);
    const all = new Float32Array(n);
    let o = 0;
    for (const c of pending) {
      all.set(c, o);
      o += c.length;
    }
    pending = [];
    const b64 = pcm16Base64(resample(all, rate, 16000));
    chain = chain.then(() => onChunk(b64));
    return chain;
  };
  const timer = setInterval(() => void flush(), everyMs);
  return {
    seconds: () => total / rate,
    level: () => lvl,
    pause: (on) => {
      paused = on;
    },
    async stop() {
      clearInterval(timer);
      proc.disconnect();
      src.disconnect();
      stream.getTracks().forEach((t) => t.stop());
      await flush();
      void ctx.close();
    },
  };
}
