/** Human-readable byte size, e.g. 1536 -> "1.5 KB". */
export function formatBytes(bytes: number): string {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.floor(Math.log(bytes) / Math.log(1024));
  const value = bytes / Math.pow(1024, i);
  const rounded = i === 0 ? value : Math.round(value * 10) / 10;
  return `${rounded} ${units[i]}`;
}

export const kindLabel: Record<"document" | "image" | "audio" | "video", string> = {
  document: "Tài liệu",
  image: "Hình ảnh",
  audio: "Âm thanh",
  video: "Video",
};

/** Human-readable date from a unix-seconds timestamp, Vietnamese locale. */
export function formatDate(unixSeconds: number | null): string {
  if (!unixSeconds) return "Không rõ";
  const d = new Date(unixSeconds * 1000);
  return d.toLocaleDateString("vi-VN", {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
