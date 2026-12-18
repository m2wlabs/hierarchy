import type { StatusBadgeTone } from "@/components/ui/StatusBadge";

export function stateTone(state: string): StatusBadgeTone {
  if (state === "approved" || state === "done" || state === "merged") return "approved";
  if (state === "blocked" || state === "failed" || state === "conflict") return "blocked";
  if (state === "in_review") return "in-review";
  if (state === "in_progress") return "in-progress";
  if (state === "claimed") return "claimed";
  return "pending";
}

export function formatTime(ms: number | null | undefined): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleString();
}

export function formatClock(ms: number | null | undefined): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

const BASE64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

export function decodeBase64(base64: string): Uint8Array {
  const clean = base64.replace(/[^A-Za-z0-9+/=]/g, "");
  const pad = clean.endsWith("==") ? 2 : clean.endsWith("=") ? 1 : 0;
  const bytes = new Uint8Array((clean.length * 3) / 4 - pad);
  let buffer = 0;
  let bits = 0;
  let index = 0;
  for (const char of clean) {
    if (char === "=") break;
    const value = BASE64.indexOf(char);
    if (value < 0) continue;
    buffer = (buffer << 6) | value;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes[index++] = (buffer >> bits) & 0xff;
    }
  }
  return bytes;
}

export function bytesToText(bytes: Uint8Array): string {
  try {
    return new TextDecoder().decode(bytes);
  } catch {
    return Array.from(bytes, (b) => String.fromCharCode(b)).join("");
  }
}

export type DiffFile = {
  path: string;
  directory: string;
  fileName: string;
  additions: number;
  deletions: number;
  lines: Array<{ kind: "add" | "del" | "ctx" | "meta"; text: string }>;
};

export function parseDiffFiles(diff: string): DiffFile[] {
  if (!diff.trim()) return [];
  const files: DiffFile[] = [];
  let current: DiffFile | null = null;
  for (const line of diff.split("\n")) {
    if (line.startsWith("diff --git ")) {
      const match = line.match(/ b\/(.+)$/);
      const path = match?.[1] ?? line.replace("diff --git ", "");
      const parts = path.split("/");
      const fileName = parts.pop() ?? path;
      current = { path, directory: parts.join("/") || ".", fileName, additions: 0, deletions: 0, lines: [] };
      files.push(current);
      continue;
    }
    if (!current) continue;
    if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("index ") || line.startsWith("new file") || line.startsWith("deleted file")) {
      current.lines.push({ kind: "meta", text: line });
      continue;
    }
    if (line.startsWith("@@")) {
      current.lines.push({ kind: "meta", text: line });
      continue;
    }
    if (line.startsWith("+")) {
      current.additions += 1;
      current.lines.push({ kind: "add", text: line });
      continue;
    }
    if (line.startsWith("-")) {
      current.deletions += 1;
      current.lines.push({ kind: "del", text: line });
      continue;
    }
    current.lines.push({ kind: "ctx", text: line });
  }
  return files;
}
