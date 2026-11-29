export interface LinkSpan {
  startCol: number;
  endCol: number;
  url: string;
}

const URL_PATTERN = /https?:\/\/[^\s<>"'`\u3000]+/g;
const TRAILING_PUNCT = /[.,;:!?)\]}'"`]+$/;

/**
 * 扫描单行中的 http/https 超链接并返回 Unicode 字符列区间（兼容中英文混排与 WebKit）
 */
export function findLinkSpans(lineText: string): LinkSpan[] {
  if (!lineText || (!lineText.includes("http://") && !lineText.includes("https://"))) {
    return [];
  }

  const chars = Array.from(lineText);
  const utf16ToCharIdx = new Int32Array(lineText.length + 1);
  let u16 = 0;
  for (let c = 0; c < chars.length; c++) {
    const step = chars[c].length;
    for (let k = 0; k < step; k++) {
      utf16ToCharIdx[u16 + k] = c;
    }
    u16 += step;
  }
  utf16ToCharIdx[lineText.length] = chars.length;

  const spans: LinkSpan[] = [];
  URL_PATTERN.lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = URL_PATTERN.exec(lineText)) !== null) {
    const raw = match[0].replace(TRAILING_PUNCT, "");
    if (raw.length <= 8) continue;
    const startCol = utf16ToCharIdx[match.index];
    const endCol = utf16ToCharIdx[match.index + raw.length];
    spans.push({ startCol, endCol, url: raw });
  }

  return spans;
}
