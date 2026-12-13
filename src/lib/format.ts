export interface TextSegment {
  text: string;
  color: string | null;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strike: boolean;
}

export const MC_COLORS: Record<string, string> = {
  "0": "#000000",
  "1": "#0000AA",
  "2": "#00AA00",
  "3": "#00AAAA",
  "4": "#AA0000",
  "5": "#AA00AA",
  "6": "#FFAA00",
  "7": "#AAAAAA",
  "8": "#555555",
  "9": "#5555FF",
  a: "#55FF55",
  b: "#55FFFF",
  c: "#FF5555",
  d: "#FF55FF",
  e: "#FFFF55",
  f: "#FFFFFF",
};

const ANSI_COLORS: Record<number, string> = {
  30: "#555555",
  31: "#FF5555",
  32: "#55FF55",
  33: "#FFFF55",
  34: "#5555FF",
  35: "#FF55FF",
  36: "#55FFFF",
  37: "#FFFFFF",
  90: "#AAAAAA",
  91: "#FF5555",
  92: "#55FF55",
  93: "#FFFF55",
  94: "#5555FF",
  95: "#FF55FF",
  96: "#55FFFF",
  97: "#FFFFFF",
};

const ANSI_PATTERN = /\u001b\[([0-9;]*)m/g;
const OTHER_ESCAPES = /\u001b\[[0-9;?]*[A-Za-z]/g;

function emptyStyle(): Omit<TextSegment, "text"> {
  return { color: null, bold: false, italic: false, underline: false, strike: false };
}

export function parseFormatted(input: string): TextSegment[] {
  const segments: TextSegment[] = [];
  let style = emptyStyle();
  let buffer = "";
  const flush = () => {
    if (buffer) {
      segments.push({ ...style, text: buffer });
      buffer = "";
    }
  };
  const normalized = input.replace(ANSI_PATTERN, (_, codes: string) => `\u0000${codes}\u0001`).replace(OTHER_ESCAPES, "");
  for (let index = 0; index < normalized.length; index++) {
    const char = normalized[index];
    if (char === "\u0000") {
      const end = normalized.indexOf("\u0001", index);
      const codes = normalized
        .slice(index + 1, end)
        .split(";")
        .map((value) => Number(value || "0"));
      flush();
      for (const code of codes) {
        if (code === 0) style = emptyStyle();
        else if (code === 1) style.bold = true;
        else if (code === 3) style.italic = true;
        else if (code === 4) style.underline = true;
        else if (code === 9) style.strike = true;
        else if (code === 39) style.color = null;
        else if (ANSI_COLORS[code]) style.color = ANSI_COLORS[code] ?? null;
      }
      index = end;
      continue;
    }
    if (char === "§" && index + 1 < normalized.length) {
      const code = normalized[index + 1]!.toLowerCase();
      flush();
      if (MC_COLORS[code]) style = { ...emptyStyle(), color: MC_COLORS[code] ?? null };
      else if (code === "l") style.bold = true;
      else if (code === "o") style.italic = true;
      else if (code === "n") style.underline = true;
      else if (code === "m") style.strike = true;
      else if (code === "r") style = emptyStyle();
      index++;
      continue;
    }
    buffer += char;
  }
  flush();
  return segments;
}

export function stripFormatting(input: string): string {
  return parseFormatted(input)
    .map((segment) => segment.text)
    .join("");
}

export function formatBytes(bytes: number | null | undefined, digits = 1): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(unit === 0 ? 0 : digits)} ${units[unit]}`;
}

export function formatMegabytes(mb: number): string {
  return mb >= 1024 && mb % 1024 === 0 ? `${mb / 1024} GB` : mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${mb} MB`;
}

export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  if (days > 0) return `${days}d ${hours}h ${minutes}m`;
  if (hours > 0) return `${hours}h ${minutes}m ${seconds}s`;
  if (minutes > 0) return `${minutes}m ${seconds}s`;
  return `${seconds}s`;
}

export function formatTime(ms: number): string {
  const date = new Date(ms);
  return date.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
}

export function formatDate(ms: number | null): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function relativeTime(ms: number | null): string {
  if (!ms) return "never";
  const delta = Date.now() - ms;
  if (delta < 60_000) return "just now";
  if (delta < 3_600_000) return `${Math.floor(delta / 60_000)} min ago`;
  if (delta < 86_400_000) return `${Math.floor(delta / 3_600_000)} h ago`;
  return `${Math.floor(delta / 86_400_000)} d ago`;
}
