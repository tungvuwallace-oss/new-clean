// Local AI step 6: which models suit this computer (pure; npm run test:models).
// Sizes are Ollama download sizes (approx.). Vietnamese quality was the main
// criterion: Qwen 3 for text, Gemma 3 / Qwen2.5-VL for reading images.

export interface ModelPick { id: string; sizeGb: number; why: string }

export const TEXT_MODELS: (ModelPick & { minRam: number })[] = [
  { id: "qwen3:1.7b", sizeGb: 1.4, minRam: 0, why: "Rất nhẹ, hợp máy 4–6 GB RAM. Trả lời cơ bản." },
  { id: "qwen3:4b", sizeGb: 2.5, minRam: 8, why: "Cân bằng cho máy 8 GB. Tiếng Việt khá, nhanh." },
  { id: "qwen3:8b", sizeGb: 5.2, minRam: 16, why: "Chất lượng tốt hơn, cần máy 16 GB trở lên." },
];

export const VISION_MODELS: (ModelPick & { minRam: number })[] = [
  { id: "gemma3:4b", sizeGb: 3.3, minRam: 8, why: "Đọc ảnh chụp giấy tờ, hoá đơn, bảng biểu; hợp máy 8 GB." },
  { id: "qwen2.5vl:7b", sizeGb: 6, minRam: 16, why: "Đọc chữ trong ảnh chính xác hơn (cả chữ viết tay, bảng); cần 16 GB." },
];

/** Best text + vision model for `ram` GB (0 = unknown → the safe middle). */
export function picksFor(ram: number): { text: ModelPick; vision: ModelPick | null; note: string } {
  const r = ram || 8;
  const fit = <T extends { minRam: number }>(xs: T[]) => xs.filter((m) => r >= m.minRam).pop() ?? null;
  const text = fit(TEXT_MODELS) ?? TEXT_MODELS[0];
  const vision = fit(VISION_MODELS);
  const note = !ram
    ? "Chưa biết dung lượng RAM — gợi ý mức cho máy 8 GB."
    : vision
      ? `Máy có ${ram} GB RAM: dùng ${text.id} để trả lời, ${vision.id} để đọc ảnh.`
      : `Máy có ${ram} GB RAM: dùng ${text.id}. Máy dưới 8 GB nên đọc ảnh bằng OCR có sẵn thay vì mô hình đọc ảnh.`;
  return { text, vision, note };
}

/** Same rule as llm::is_vision_model in Rust. */
export function isVisionModel(name: string): boolean {
  const n = name.toLowerCase();
  return (n.startsWith("gemma3") && !n.startsWith("gemma3:1b") && !n.startsWith("gemma3:270m"))
    || ["qwen2.5vl", "qwen2.5-vl", "qwen3-vl", "llava", "minicpm-v", "llama3.2-vision", "granite3.2-vision", "moondream"].some((k) => n.startsWith(k));
}

/** The installed vision model to use (stronger ones first), or "". */
export function pickVisionModel(installed: string[]): string {
  const v = installed.filter(isVisionModel);
  const rank = (m: string) => (m.startsWith("qwen2.5vl") || m.startsWith("qwen3-vl") ? 0 : m.startsWith("gemma3") ? 1 : 2);
  return v.sort((a, b) => rank(a) - rank(b))[0] ?? "";
}
