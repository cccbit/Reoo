import { createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { MinimapRow, SearchMatch } from "../api/bridge";

interface MinimapProps {
  showMinimap: boolean;
  editorHovered: boolean;
  rows: MinimapRow[];
  totalLines: number;
  startLine: number;
  visibleLines: number;
  primaryLine: number;
  findMatches: SearchMatch[];
  onSeekLine: (line: number) => void;
}

const CODE_PREVIEW_WIDTH = 68;
const RULER_WIDTH = 14;

/**
 * 编辑器最右侧一体化组件：[代码缩略图 (可选)] + [14px 标准滚动条概览标尺]
 * 彻底替代原生垂直滚动条，仅保留唯一一条高辨识度 VS Code 风格滚动条概览标尺。
 */
export function Minimap(props: MinimapProps) {
  let containerRef: HTMLDivElement | undefined;
  let canvasRef: HTMLCanvasElement | undefined;
  const [hovered, setHovered] = createSignal(false);
  let dragging = false;

  const totalWidth = () => (props.showMinimap ? CODE_PREVIEW_WIDTH + RULER_WIDTH : RULER_WIDTH);

  const draw = () => {
    const canvas = canvasRef;
    const box = containerRef;
    if (!canvas || !box) return;

    const dpr = window.devicePixelRatio || 1;
    const h = Math.max(100, box.clientHeight);
    const w = totalWidth();

    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const style = getComputedStyle(document.documentElement);
    const accent = style.getPropertyValue("--accent").trim() || "#94a3b8";
    const textMuted = style.getPropertyValue("--text-muted").trim() || "#636c80";
    const scrollThumb = style.getPropertyValue("--scrollbar-thumb").trim() || "#4b5368";
    const tokKeyword = style.getPropertyValue("--tok-keyword").trim() || "#c084fc";
    const tokString = style.getPropertyValue("--tok-string").trim() || "#6ee7b7";
    const tokComment = style.getPropertyValue("--tok-comment").trim() || "#6b7488";

    const rows = props.rows;
    const total = Math.max(1, props.totalLines);
    const rulerX = props.showMinimap ? CODE_PREVIEW_WIDTH : 0;

    // 1. 左侧代码缩略图轮廓（仅开启缩略图时绘制）
    if (props.showMinimap) {
      const codeAreaW = CODE_PREVIEW_WIDTH - 6;
      if (rows.length > 0) {
        const rowStep = Math.min(3, h / Math.max(rows.length, 1));
        const barH = Math.max(1.2, rowStep * 0.65);

        for (let i = 0; i < rows.length; i++) {
          const r = rows[i];
          if (r.len === 0) continue;
          const y = i * rowStep;
          if (y > h) break;

          const x = 4 + Math.min(r.indent * 0.85, codeAreaW - 4);
          const bw = Math.min(Math.max(2, r.len * 0.64), Math.max(2, codeAreaW - x));

          ctx.globalAlpha = r.tone === 1 ? 0.28 : 0.48;
          ctx.fillStyle =
            r.tone === 1
              ? tokComment
              : r.tone === 2
                ? tokKeyword
                : r.tone === 3
                  ? tokString
                  : textMuted;
          ctx.fillRect(x, y, bw, barH);
        }
        ctx.globalAlpha = 1;
      }

      // 缩略图可视区半透明阴影框
      const scaleH = rows.length * 3 > h ? h : Math.max(24, rows.length * 3);
      const mapTop = (props.startLine / total) * scaleH;
      const mapH = Math.max(24, Math.min(scaleH, (props.visibleLines / total) * scaleH));
      ctx.fillStyle = accent;
      ctx.globalAlpha = hovered() || dragging ? 0.16 : 0.1;
      ctx.fillRect(0, mapTop, CODE_PREVIEW_WIDTH, mapH);
      ctx.globalAlpha = 1;

      // 缩略图与最右侧滚动条概览标尺分隔线（极轻盈低对比度）
      ctx.fillStyle = "rgba(128, 128, 128, 0.08)";
      ctx.fillRect(rulerX, 0, 1, h);
    }

    // 2. 最右侧 14px 一体化滚动条概览标尺（单行/未满屏且未悬浮时近乎隐入背景）
    const isShortDoc = props.totalLines <= 1;
    const isActiveHover = props.editorHovered || hovered() || dragging;
    const maxStart = Math.max(1, total - Math.max(1, props.visibleLines));
    const thumbRatio = Math.min(1, props.visibleLines / total);
    const thumbH = Math.max(28, Math.round(thumbRatio * h));
    const scrollFrac = Math.min(1, props.startLine / maxStart);
    const thumbY = Math.round(scrollFrac * Math.max(0, h - thumbH));

    // 滚动滑块主体（与底部横向滚动条保持完全一致的直角扁平质感与色阶）
    ctx.fillStyle = "rgba(128, 138, 158, 1)";
    if (isShortDoc && !isActiveHover) {
      ctx.globalAlpha = 0.05;
    } else {
      ctx.globalAlpha = dragging ? 0.78 : hovered() ? 0.58 : 0.35;
    }
    ctx.fillRect(rulerX + 2, thumbY, RULER_WIDTH - 4, thumbH);
    ctx.globalAlpha = 1;

    // 概览标尺：查找匹配琥珀色刻度
    if (props.findMatches.length > 0) {
      ctx.fillStyle = "#f59e0b";
      for (const m of props.findMatches) {
        const my = (m.line / total) * h;
        ctx.fillRect(rulerX + 2, my, RULER_WIDTH - 4, 2.5);
      }
    }

    // 概览标尺：当前光标行主题色刻度（单行未悬浮时同样弱化隐入背景）
    if (!isShortDoc || isActiveHover) {
      const curY = (props.primaryLine / total) * h;
      ctx.fillStyle = accent;
      ctx.globalAlpha = isActiveHover ? 0.9 : 0.55;
      ctx.fillRect(rulerX + 1, curY, RULER_WIDTH - 2, 2.5);
      ctx.globalAlpha = 1;
    }
  };

  const seekAtClientY = (clientY: number) => {
    if (!containerRef) return;
    const rect = containerRef.getBoundingClientRect();
    const h = Math.max(1, rect.height);
    const ratio = Math.max(0, Math.min(1, (clientY - rect.top) / h));
    const maxStart = Math.max(0, props.totalLines - Math.max(1, Math.floor(props.visibleLines * 0.7)));
    const targetLine = Math.floor(ratio * maxStart);
    props.onSeekLine(targetLine);
  };

  onMount(() => {
    draw();
    const ro = new ResizeObserver(draw);
    if (containerRef) ro.observe(containerRef);

    const onMove = (e: MouseEvent) => {
      if (dragging) seekAtClientY(e.clientY);
    };
    const onUp = () => {
      if (dragging) {
        dragging = false;
        draw();
      }
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);

    onCleanup(() => {
      ro.disconnect();
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    });
  });

  createEffect(() => {
    props.showMinimap;
    props.editorHovered;
    props.rows;
    props.totalLines;
    props.startLine;
    props.visibleLines;
    props.primaryLine;
    props.findMatches;
    hovered();
    draw();
  });

  return (
    <div
      ref={containerRef}
      class="minimap-pane"
      style={{ width: `${totalWidth()}px` }}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        dragging = true;
        seekAtClientY(e.clientY);
        draw();
      }}
    >
      <canvas
        ref={canvasRef}
        class="minimap-canvas"
        style={{ width: `${totalWidth()}px` }}
      />
    </div>
  );
}
