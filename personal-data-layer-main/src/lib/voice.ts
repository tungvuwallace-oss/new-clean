// Voice-to-text via the Web Speech API. NOTE: availability depends on the
// platform's webview — macOS WKWebView (used by Tauri) may not expose
// SpeechRecognition. We feature-detect and degrade gracefully so the mic button
// never fails silently; if unsupported we point the user to the OS dictation.

type Recognition = {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onresult: ((e: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
};

export function speechSupported(): boolean {
  const w = window as unknown as Record<string, unknown>;
  return Boolean(w.SpeechRecognition || w.webkitSpeechRecognition);
}

/** Start a single dictation. Calls onText with the recognized text, onDone when
 *  finished (success or error), and onError with a human message on failure.
 *  Returns a stop() function, or null if speech isn't supported. */
export function startDictation(opts: {
  lang?: string;
  onText: (text: string) => void;
  onError?: (msg: string) => void;
  onDone?: () => void;
}): (() => void) | null {
  const w = window as unknown as Record<string, unknown>;
  const Ctor = (w.SpeechRecognition || w.webkitSpeechRecognition) as
    | (new () => Recognition)
    | undefined;
  if (!Ctor) return null;

  let rec: Recognition;
  try {
    rec = new Ctor();
  } catch {
    return null;
  }
  rec.lang = opts.lang ?? "vi-VN";
  rec.interimResults = true;
  rec.continuous = false;

  rec.onresult = (e) => {
    let text = "";
    for (let i = 0; i < e.results.length; i++) {
      text += e.results[i][0].transcript;
    }
    opts.onText(text);
  };
  rec.onerror = (e) => {
    const map: Record<string, string> = {
      "not-allowed": "Chưa cấp quyền micro. Bật trong Cài đặt hệ thống → Quyền riêng tư → Micro.",
      "no-speech": "Không nghe thấy giọng nói. Thử lại.",
      "audio-capture": "Không tìm thấy micro.",
      "network": "Nhận giọng nói cần mạng nhưng không kết nối được.",
      "service-not-allowed": "Webview không hỗ trợ nhận giọng nói. Dùng Đọc chính tả của macOS.",
    };
    opts.onError?.(map[e.error] ?? `Lỗi nhận giọng nói: ${e.error}`);
  };
  rec.onend = () => opts.onDone?.();

  try {
    rec.start();
  } catch {
    opts.onError?.("Không khởi động được nhận giọng nói trong webview này.");
    opts.onDone?.();
    return null;
  }
  return () => {
    try {
      rec.stop();
    } catch {
      /* ignore */
    }
  };
}
