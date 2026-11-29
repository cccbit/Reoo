import { SWATCH_SLOT_WIDTH } from "./colorSwatch";

let measureCtx: CanvasRenderingContext2D | null = null;
let cachedFont = "";
let charWidthCache = new Map<string, number>();

function getCtx(font: string): CanvasRenderingContext2D {
  if (!measureCtx) {
    const canvas = document.createElement("canvas");
    measureCtx = canvas.getContext("2d")!;
  }
  if (cachedFont !== font) {
    measureCtx.font = font;
    cachedFont = font;
    charWidthCache = new Map<string, number>();
  }
  return measureCtx;
}

/** O(1) 缓存单字符像素宽度，避免长单行（如压缩 JS）反复调用 Canvas measureText */
export function measureCharWidth(ch: string, font: string): number {
  const ctx = getCtx(font);
  const key = ch === "\t" ? "    " : ch;
  const cached = charWidthCache.get(key);
  if (cached !== undefined) return cached;
  const w = ctx.measureText(key).width;
  if (charWidthCache.size < 4096) {
    charWidthCache.set(key, w);
  }
  return w;
}

export function makeCanvasFont(fontSize: number, fontFamilyCss: string): string {
  return `${fontSize}px ${fontFamilyCss}`;
}

export interface VisualRow {
  rowIndex: number;
  startCol: number;
  endCol: number;
}

/**
 * 基于单字符缓存 O(col) 极速测量前 col 个字符像素宽度（零字符串拼接、零整串 Canvas 排版）
 */
export function measurePrefixWidth(
  text: string,
  col: number,
  swatchCols: number[] = [],
  font: string
): number {
  let acc = 0;
  for (const sc of swatchCols) {
    if (sc < col) {
      acc += SWATCH_SLOT_WIDTH;
    } else {
      break;
    }
  }
  if (col <= 0 || !text) return acc;

  let count = 0;
  for (const ch of text) {
    if (count >= col) break;
    acc += measureCharWidth(ch, font);
    count++;
  }
  return acc;
}

/**
 * 极速测量整行像素总宽度（用于不自动换行模式下精确撑开底部横向滚动条宽度）
 */
export function measureLineWidth(
  text: string,
  swatchCount: number,
  font: string
): number {
  let acc = swatchCount * SWATCH_SLOT_WIDTH;
  for (const ch of text) {
    acc += measureCharWidth(ch, font);
  }
  return acc;
}

/**
 * 根据鼠标点击的相对 X 像素坐标反算最贴近的 Unicode 字符列号（跳过小方块占位）
 */
export function hitTestColumn(
  text: string,
  targetX: number,
  swatchCols: number[] = [],
  font: string
): number {
  if (targetX <= 0 || !text) return 0;
  const swatchSet = swatchCols.length > 0 ? new Set(swatchCols) : null;
  let acc = 0;
  let i = 0;

  for (const ch of text) {
    if (swatchSet?.has(i)) {
      if (targetX < acc + SWATCH_SLOT_WIDTH * 0.5) {
        return i;
      }
      acc += SWATCH_SLOT_WIDTH;
    }
    const w = measureCharWidth(ch, font);
    if (acc + w * 0.5 >= targetX) {
      return i;
    }
    acc += w;
    i++;
  }
  return i;
}

/**
 * 确定性自动换行布局拆分：基于字符宽度缓存实现 O(N) 极速拆分。
 */
export function wrapLineIntoVisualRows(
  lineText: string,
  maxWidth: number,
  swatchCols: number[],
  font: string
): VisualRow[] {
  if (!lineText) {
    return [{ rowIndex: 0, startCol: 0, endCol: 0 }];
  }
  if (maxWidth <= 0) {
    // 不自动换行快路径：仅计数 Unicode 字符长度
    let len = 0;
    for (const _ch of lineText) len++;
    return [{ rowIndex: 0, startCol: 0, endCol: len }];
  }

  const swatchSet = swatchCols.length > 0 ? new Set(swatchCols) : null;
  const rows: VisualRow[] = [];
  let rowStart = 0;
  let acc = 0;
  let i = 0;

  for (const ch of lineText) {
    const sw = swatchSet?.has(i) ? SWATCH_SLOT_WIDTH : 0;
    const w = measureCharWidth(ch, font) + sw;

    if (i > rowStart && acc + w > maxWidth) {
      rows.push({ rowIndex: rows.length, startCol: rowStart, endCol: i });
      rowStart = i;
      acc = w;
    } else {
      acc += w;
    }
    i++;
  }

  rows.push({ rowIndex: rows.length, startCol: rowStart, endCol: i });
  return rows;
}
