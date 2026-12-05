// "Kiểm tra bản mới": compares this build's version with the latest published
// release. The repository comes from the build (release workflow sets
// VITE_RELEASES_REPO); a build without it simply hides the check.
export const RELEASES_REPO: string = (import.meta.env?.VITE_RELEASES_REPO as string | undefined) ?? "";

export function releasesPage(): string {
  return RELEASES_REPO ? `https://github.com/${RELEASES_REPO}/releases/latest` : "";
}

/** "v1.2.0" > "1.1.9"? Missing parts count as 0; anything after "-" is ignored. */
export function isNewer(latest: string, current: string): boolean {
  const parts = (v: string) => v.replace(/^v/i, "").split("-")[0].split(".").map((x) => parseInt(x, 10) || 0);
  const a = parts(latest), b = parts(current);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d !== 0) return d > 0;
  }
  return false;
}

export type UpdateCheck =
  | { kind: "latest" }
  | { kind: "newer"; version: string; url: string }
  | { kind: "failed" };

export async function checkForUpdate(current: string): Promise<UpdateCheck> {
  if (!RELEASES_REPO) return { kind: "failed" };
  try {
    const r = await fetch(`https://api.github.com/repos/${RELEASES_REPO}/releases/latest`, {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!r.ok) return { kind: "failed" };
    const j = (await r.json()) as { tag_name?: string; html_url?: string };
    if (!j.tag_name) return { kind: "failed" };
    return isNewer(j.tag_name, current)
      ? { kind: "newer", version: j.tag_name.replace(/^v/i, ""), url: j.html_url || releasesPage() }
      : { kind: "latest" };
  } catch {
    return { kind: "failed" };
  }
}
