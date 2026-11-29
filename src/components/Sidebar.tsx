import { For, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { ChevronDown, ChevronRight, FileCode2, Folder, FolderOpen } from "lucide-solid";
import { api, FileNode, WorkspaceSearchHit } from "../api/bridge";
import { I18nDict } from "../i18n";

interface SidebarProps {
  mode: "files" | "search";
  workspaceRoot: string | null;
  activePath: string | null;
  t: I18nDict;
  onModeChange: (mode: "files" | "search") => void;
  onPickFolder: () => void;
  onOpenFile: (path: string, line?: number) => void;
  onFileDeleted?: (path: string) => void;
  onFileRenamed?: (oldPath: string, newPath: string) => void;
  onWorkspaceChanged?: () => void;
}

interface TreeClipboard {
  path: string;
  isCut: boolean;
}

interface TreeCtxState {
  x: number;
  y: number;
  node: FileNode | null; // null 表示右键了根目录空白处
}

interface CreatingState {
  parentDir: string;
  isDir: boolean;
}

function normPath(p: string | null | undefined): string {
  if (!p) return "";
  return p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

interface TreeBranchProps {
  node: FileNode;
  depth: number;
  activePath: string | null;
  revision: number;
  cutPath: string | null;
  renamingPath: string | null;
  creating: CreatingState | null;
  inlineError: string | null;
  t: I18nDict;
  isExpanded: (path: string) => boolean;
  onToggleDir: (path: string) => void;
  onExpandDir: (path: string) => void;
  onOpenFile: (path: string) => void;
  onContextMenu: (e: MouseEvent, node: FileNode) => void;
  onCommitRename: (node: FileNode, newName: string) => Promise<boolean>;
  onCancelRename: () => void;
  onCommitCreate: (parentDir: string, name: string, isDir: boolean) => Promise<boolean>;
  onCancelCreate: () => void;
  onClearInlineError: () => void;
}

function TreeBranch(props: TreeBranchProps) {
  const [children, setChildren] = createSignal<FileNode[]>([]);
  let rowRef: HTMLDivElement | undefined;
  let renameInputRef: HTMLInputElement | undefined;
  let createInputRef: HTMLInputElement | undefined;
  let skipCreateBlur = false;
  let skipRenameBlur = false;

  const expanded = () => props.node.is_dir && props.isExpanded(props.node.path);
  const isActive = () =>
    Boolean(props.activePath) && normPath(props.activePath) === normPath(props.node.path);
  const isRenaming = () =>
    Boolean(props.renamingPath) && normPath(props.renamingPath) === normPath(props.node.path);
  const isCreatingHere = () =>
    Boolean(props.creating) &&
    props.node.is_dir &&
    normPath(props.creating!.parentDir) === normPath(props.node.path);

  // 展开状态变化或目录变更（粘贴/重命名/删除/新建）后自动刷新子目录，且绝不丢失展开状态
  createEffect(() => {
    const _rev = props.revision;
    if (expanded()) {
      api.listDir(props.node.path).then(setChildren).catch(() => {});
    }
  });

  // 如果要在当前目录下新建文件/文件夹，自动展开并聚焦输入框
  createEffect(() => {
    if (isCreatingHere()) {
      if (!expanded()) {
        props.onExpandDir(props.node.path);
      }
      requestAnimationFrame(() => createInputRef?.focus());
    }
  });

  // 当前文件被打开或选中时，滚动到侧边栏可视区域
  createEffect(() => {
    if (isActive()) {
      requestAnimationFrame(() => {
        rowRef?.scrollIntoView({ block: "nearest" });
      });
    }
  });

  createEffect(() => {
    if (isRenaming()) {
      requestAnimationFrame(() => {
        if (!renameInputRef) return;
        renameInputRef.focus();
        const dot = props.node.name.lastIndexOf(".");
        if (!props.node.is_dir && dot > 0) {
          renameInputRef.setSelectionRange(0, dot);
        } else {
          renameInputRef.select();
        }
      });
    }
  });

  const toggle = () => {
    if (isRenaming()) return;
    if (!props.node.is_dir) {
      props.onOpenFile(props.node.path);
      return;
    }
    props.onToggleDir(props.node.path);
  };

  return (
    <>
      <div
        ref={rowRef}
        class={`tree-row${isActive() ? " active" : ""}${
          props.cutPath && normPath(props.cutPath) === normPath(props.node.path) ? " cut" : ""
        }`}
        style={{ "padding-left": `${8 + props.depth * 14}px` }}
        onClick={toggle}
        onContextMenu={(e) => props.onContextMenu(e, props.node)}
        title={props.node.path}
      >
        <Show
          when={props.node.is_dir}
          fallback={<FileCode2 size={14} style={{ "flex-shrink": "0", opacity: "0.7" }} />}
        >
          {expanded() ? (
            <ChevronDown size={13} style={{ "flex-shrink": "0" }} />
          ) : (
            <ChevronRight size={13} style={{ "flex-shrink": "0" }} />
          )}
          {expanded() ? (
            <FolderOpen size={14} style={{ "flex-shrink": "0", color: "var(--accent)" }} />
          ) : (
            <Folder size={14} style={{ "flex-shrink": "0", opacity: "0.8" }} />
          )}
        </Show>

        <Show
          when={isRenaming()}
          fallback={<span>{props.node.name}</span>}
        >
          <input
            ref={renameInputRef}
            class={`tree-inline-input${props.inlineError ? " error" : ""}`}
            value={props.node.name}
            onClick={(e) => e.stopPropagation()}
            onInput={() => props.onClearInlineError()}
            onKeyDown={async (e) => {
              e.stopPropagation();
              if (e.key === "Enter") {
                e.preventDefault();
                skipRenameBlur = true;
                const ok = await props.onCommitRename(props.node, e.currentTarget.value);
                if (!ok) {
                  skipRenameBlur = false;
                  requestAnimationFrame(() => renameInputRef?.focus());
                }
              } else if (e.key === "Escape") {
                skipRenameBlur = true;
                props.onCancelRename();
              }
            }}
            onBlur={(e) => {
              if (skipRenameBlur) {
                skipRenameBlur = false;
                return;
              }
              if (props.inlineError) {
                props.onCancelRename();
                return;
              }
              void props.onCommitRename(props.node, e.currentTarget.value);
            }}
          />
        </Show>
      </div>

      <Show when={isRenaming() && props.inlineError}>
        <div
          class="tree-inline-error"
          style={{ "margin-left": `${8 + props.depth * 14}px` }}
        >
          {props.inlineError}
        </div>
      </Show>

      <Show when={expanded()}>
        <Show when={isCreatingHere() ? props.creating : null}>
          {(c) => (
            <>
              <div
                class="tree-row"
                style={{ "padding-left": `${8 + (props.depth + 1) * 14}px` }}
                onClick={(e) => e.stopPropagation()}
              >
                {c().isDir ? (
                  <Folder size={14} style={{ "flex-shrink": "0", color: "var(--accent)" }} />
                ) : (
                  <FileCode2 size={14} style={{ "flex-shrink": "0", color: "var(--accent)" }} />
                )}
                <input
                  ref={createInputRef}
                  class={`tree-inline-input${props.inlineError ? " error" : ""}`}
                  placeholder={props.t.treeNewNamePlaceholder}
                  onInput={() => props.onClearInlineError()}
                  onKeyDown={async (e) => {
                    e.stopPropagation();
                    if (e.key === "Enter") {
                      e.preventDefault();
                      skipCreateBlur = true;
                      const ok = await props.onCommitCreate(
                        c().parentDir,
                        e.currentTarget.value,
                        c().isDir
                      );
                      if (!ok) {
                        skipCreateBlur = false;
                        requestAnimationFrame(() => createInputRef?.focus());
                      }
                    } else if (e.key === "Escape") {
                      skipCreateBlur = true;
                      props.onCancelCreate();
                    }
                  }}
                  onBlur={(e) => {
                    if (skipCreateBlur) {
                      skipCreateBlur = false;
                      return;
                    }
                    if (props.inlineError) {
                      props.onCancelCreate();
                      return;
                    }
                    const val = e.currentTarget.value.trim();
                    if (val) void props.onCommitCreate(c().parentDir, val, c().isDir);
                    else props.onCancelCreate();
                  }}
                />
              </div>
              <Show when={props.inlineError}>
                <div
                  class="tree-inline-error"
                  style={{ "margin-left": `${8 + (props.depth + 1) * 14}px` }}
                >
                  {props.inlineError}
                </div>
              </Show>
            </>
          )}
        </Show>

        <For each={children()}>
          {(child) => (
            <TreeBranch
              node={child}
              depth={props.depth + 1}
              activePath={props.activePath}
              revision={props.revision}
              cutPath={props.cutPath}
              renamingPath={props.renamingPath}
              creating={props.creating}
              inlineError={props.inlineError}
              t={props.t}
              isExpanded={props.isExpanded}
              onToggleDir={props.onToggleDir}
              onExpandDir={props.onExpandDir}
              onOpenFile={props.onOpenFile}
              onContextMenu={props.onContextMenu}
              onCommitRename={props.onCommitRename}
              onCancelRename={props.onCancelRename}
              onCommitCreate={props.onCommitCreate}
              onCancelCreate={props.onCancelCreate}
              onClearInlineError={props.onClearInlineError}
            />
          )}
        </For>
      </Show>
    </>
  );
}

export function Sidebar(props: SidebarProps) {
  let rootCreateInputRef: HTMLInputElement | undefined;
  let skipRootCreateBlur = false;
  let lastWorkspaceRoot: string | null = null;

  const [rootNodes, setRootNodes] = createSignal<FileNode[]>([]);
  const [expandedDirs, setExpandedDirs] = createSignal<Set<string>>(new Set());
  const [searchQuery, setSearchQuery] = createSignal("");
  const [searchHits, setSearchHits] = createSignal<WorkspaceSearchHit[]>([]);
  const [searching, setSearching] = createSignal(false);

  const [revision, setRevision] = createSignal(0);
  const [treeClip, setTreeClip] = createSignal<TreeClipboard | null>(null);
  const [ctx, setCtx] = createSignal<TreeCtxState | null>(null);
  const [renamingPath, setRenamingPath] = createSignal<string | null>(null);
  const [creating, setCreating] = createSignal<CreatingState | null>(null);
  const [inlineError, setInlineError] = createSignal<string | null>(null);
  const [pendingDelete, setPendingDelete] = createSignal<FileNode | null>(null);

  const isExpanded = (path: string) => expandedDirs().has(normPath(path));

  const toggleDir = (path: string) => {
    const key = normPath(path);
    setExpandedDirs((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const expandDir = (path: string) => {
    const key = normPath(path);
    if (!key) return;
    setExpandedDirs((prev) => {
      if (prev.has(key)) return prev;
      const next = new Set(prev);
      next.add(key);
      return next;
    });
  };

  const expandAncestors = (targetPath: string, includeSelf = false) => {
    const root = props.workspaceRoot;
    if (!root || !targetPath) return;
    const normRoot = normPath(root);
    const normTarget = normPath(targetPath);
    if (normTarget !== normRoot && !normTarget.startsWith(normRoot + "/")) return;

    const rel = normTarget.slice(normRoot.length).replace(/^\/+/, "");
    if (!rel) return;
    const parts = rel.split("/");
    const limit = includeSelf ? parts.length : parts.length - 1;
    if (limit <= 0) return;

    setExpandedDirs((prev) => {
      let changed = false;
      const next = new Set(prev);
      let acc = normRoot;
      for (let i = 0; i < limit; i++) {
        acc = `${acc}/${parts[i]}`;
        if (!next.has(acc)) {
          next.add(acc);
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  };

  const bumpRevision = () => {
    setRevision((r) => r + 1);
    props.onWorkspaceChanged?.();
  };

  createEffect(() => {
    const root = props.workspaceRoot;
    const _rev = revision();
    if (root !== lastWorkspaceRoot) {
      lastWorkspaceRoot = root;
      setExpandedDirs(new Set<string>());
    }
    if (!root) {
      setRootNodes([]);
      return;
    }
    api.listDir(root).then(setRootNodes).catch(() => setRootNodes([]));
  });

  // 当前打开的文件变化时，自动展开其祖先目录并高亮选中
  createEffect(() => {
    const active = props.activePath;
    if (active && props.workspaceRoot) {
      expandAncestors(active, false);
    }
  });

  createEffect(() => {
    const c = creating();
    if (c && props.workspaceRoot && normPath(c.parentDir) === normPath(props.workspaceRoot)) {
      requestAnimationFrame(() => rootCreateInputRef?.focus());
    }
  });

  onMount(() => {
    const closeCtx = () => setCtx(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setCtx(null);
        setPendingDelete(null);
      }
    };
    window.addEventListener("click", closeCtx);
    window.addEventListener("keydown", onKey);
    onCleanup(() => {
      window.removeEventListener("click", closeCtx);
      window.removeEventListener("keydown", onKey);
    });
  });

  const openContextMenu = (e: MouseEvent, node: FileNode | null) => {
    if (!props.workspaceRoot) return;
    e.preventDefault();
    e.stopPropagation();
    const menuW = 215;
    const menuH = 310;
    const x = Math.min(e.clientX, window.innerWidth - menuW - 8);
    const y = Math.min(e.clientY, window.innerHeight - menuH - 8);
    setCtx({ x: Math.max(8, x), y: Math.max(8, y), node });
  };

  const getRelativePath = (fullPath: string): string => {
    const root = props.workspaceRoot;
    if (!root) return fullPath;
    const normRoot = root.replace(/\\/g, "/").replace(/\/+$/, "");
    const normFull = fullPath.replace(/\\/g, "/");
    if (normFull.toLowerCase().startsWith(normRoot.toLowerCase() + "/")) {
      return normFull.slice(normRoot.length + 1);
    }
    return normFull;
  };

  const handlePaste = async (destDir: string) => {
    const clip = treeClip();
    if (!clip) return;
    try {
      await api.fsPaste(clip.path, destDir, clip.isCut);
      if (clip.isCut) {
        setTreeClip(null);
      }
      expandAncestors(destDir, true);
      bumpRevision();
    } catch {
      // 忽略无效粘贴
    }
  };

  const handleCommitRename = async (node: FileNode, newName: string): Promise<boolean> => {
    if (!renamingPath()) return true;
    const trimmed = newName.trim();
    if (!trimmed || trimmed === node.name) {
      setRenamingPath(null);
      setInlineError(null);
      return true;
    }
    try {
      const newPath = await api.fsRename(node.path, trimmed);
      setRenamingPath(null);
      setInlineError(null);
      props.onFileRenamed?.(node.path, newPath);
      bumpRevision();
      return true;
    } catch (err) {
      setInlineError(String(err));
      return false;
    }
  };

  const handleCommitCreate = async (
    parentDir: string,
    name: string,
    isDir: boolean
  ): Promise<boolean> => {
    if (!creating()) return true;
    const trimmed = name.trim();
    if (!trimmed) {
      setCreating(null);
      setInlineError(null);
      return true;
    }
    try {
      const createdPath = await api.fsCreateEntry(parentDir, trimmed, isDir);
      setCreating(null);
      setInlineError(null);
      // 保持目标父目录及其祖先目录展开，绝不折叠
      expandAncestors(parentDir, true);
      bumpRevision();
      if (!isDir) {
        props.onOpenFile(createdPath);
      }
      return true;
    } catch (err) {
      // 同名文件/文件夹冲突或非法名称时，保留输入框并清晰提示原因
      setInlineError(String(err));
      return false;
    }
  };

  const cancelCreate = () => {
    setCreating(null);
    setInlineError(null);
  };

  const cancelRename = () => {
    setRenamingPath(null);
    setInlineError(null);
  };

  const handleConfirmDelete = async () => {
    const target = pendingDelete();
    setPendingDelete(null);
    if (!target) return;
    try {
      await api.fsDelete(target.path);
      if (treeClip()?.path === target.path) {
        setTreeClip(null);
      }
      props.onFileDeleted?.(target.path);
      bumpRevision();
    } catch {
      // 忽略删除失败
    }
  };

  const runSearch = async (q: string) => {
    setSearchQuery(q);
    if (!props.workspaceRoot || q.trim().length < 2) {
      setSearchHits([]);
      return;
    }
    setSearching(true);
    try {
      const hits = await api.searchWorkspace(props.workspaceRoot, q, false, false);
      setSearchHits(hits);
    } catch {
      setSearchHits([]);
    } finally {
      setSearching(false);
    }
  };

  return (
    <aside class="sidebar">
      <div class="sidebar-header">
        <div class="sidebar-tabs">
          <button
            class={`sidebar-tab-btn${props.mode === "files" ? " active" : ""}`}
            onClick={() => props.onModeChange("files")}
          >
            {props.t.files}
          </button>
          <button
            class={`sidebar-tab-btn${props.mode === "search" ? " active" : ""}`}
            onClick={() => props.onModeChange("search")}
          >
            {props.t.search}
          </button>
        </div>
        <Show when={props.workspaceRoot}>
          <button
            class="icon-btn"
            title={props.t.switchFolder}
            onClick={props.onPickFolder}
          >
            <FolderOpen size={14} />
          </button>
        </Show>
      </div>

      <Show when={props.mode === "files"}>
        <div
          class="sidebar-content scroller"
          onContextMenu={(e) => openContextMenu(e, null)}
        >
          <Show
            when={props.workspaceRoot}
            fallback={
              <div class="empty-folder-box">
                <div>{props.t.noFolderHint}</div>
                <button class="primary-btn" onClick={props.onPickFolder}>
                  <FolderOpen size={14} />
                  {props.t.openFolder}
                </button>
              </div>
            }
          >
            <Show
              when={
                creating() && normPath(creating()!.parentDir) === normPath(props.workspaceRoot)
                  ? creating()
                  : null
              }
            >
              {(c) => (
                <>
                  <div class="tree-row" style={{ "padding-left": "8px" }}>
                    {c().isDir ? (
                      <Folder size={14} style={{ "flex-shrink": "0", color: "var(--accent)" }} />
                    ) : (
                      <FileCode2 size={14} style={{ "flex-shrink": "0", color: "var(--accent)" }} />
                    )}
                    <input
                      ref={rootCreateInputRef}
                      class={`tree-inline-input${inlineError() ? " error" : ""}`}
                      placeholder={props.t.treeNewNamePlaceholder}
                      onInput={() => setInlineError(null)}
                      onKeyDown={async (e) => {
                        e.stopPropagation();
                        if (e.key === "Enter") {
                          e.preventDefault();
                          skipRootCreateBlur = true;
                          const ok = await handleCommitCreate(
                            c().parentDir,
                            e.currentTarget.value,
                            c().isDir
                          );
                          if (!ok) {
                            skipRootCreateBlur = false;
                            requestAnimationFrame(() => rootCreateInputRef?.focus());
                          }
                        } else if (e.key === "Escape") {
                          skipRootCreateBlur = true;
                          cancelCreate();
                        }
                      }}
                      onBlur={(e) => {
                        if (skipRootCreateBlur) {
                          skipRootCreateBlur = false;
                          return;
                        }
                        if (inlineError()) {
                          cancelCreate();
                          return;
                        }
                        const val = e.currentTarget.value.trim();
                        if (val) void handleCommitCreate(c().parentDir, val, c().isDir);
                        else cancelCreate();
                      }}
                    />
                  </div>
                  <Show when={inlineError()}>
                    <div class="tree-inline-error">{inlineError()}</div>
                  </Show>
                </>
              )}
            </Show>

            <For each={rootNodes()}>
              {(node) => (
                <TreeBranch
                  node={node}
                  depth={0}
                  activePath={props.activePath}
                  revision={revision()}
                  cutPath={treeClip()?.isCut ? treeClip()!.path : null}
                  renamingPath={renamingPath()}
                  creating={creating()}
                  inlineError={inlineError()}
                  t={props.t}
                  isExpanded={isExpanded}
                  onToggleDir={toggleDir}
                  onExpandDir={expandDir}
                  onOpenFile={(p) => props.onOpenFile(p)}
                  onContextMenu={openContextMenu}
                  onCommitRename={handleCommitRename}
                  onCancelRename={cancelRename}
                  onCommitCreate={handleCommitCreate}
                  onCancelCreate={cancelCreate}
                  onClearInlineError={() => setInlineError(null)}
                />
              )}
            </For>
          </Show>
        </div>
      </Show>

      <Show when={props.mode === "search"}>
        <div class="search-panel">
          <input
            class="input-minimal"
            placeholder={
              props.workspaceRoot ? props.t.searchPlaceholder : props.t.searchNeedFolder
            }
            disabled={!props.workspaceRoot}
            value={searchQuery()}
            onInput={(e) => runSearch(e.currentTarget.value)}
          />
          <div style={{ "font-size": "11px", color: "var(--text-muted)" }}>
            {searching() ? props.t.searching : props.t.searchResults(searchHits().length)}
          </div>
          <div class="sidebar-content scroller" style={{ padding: "0" }}>
            <For each={searchHits()}>
              {(hit) => (
                <div
                  class="search-hit"
                  onClick={() => props.onOpenFile(hit.path, hit.line)}
                >
                  <div class="search-hit-file">
                    {hit.relative_path}:{hit.line + 1}
                  </div>
                  <div class="search-hit-line">{hit.preview}</div>
                </div>
              )}
            </For>
          </div>
        </div>
      </Show>

      {/* 侧边栏文件树上下文右键菜单 */}
      <Show when={ctx()}>
        {(menu) => {
          const node = () => menu().node;
          const isRootEmpty = () => node() === null;
          const isFolderTarget = () => isRootEmpty() || node()!.is_dir;
          const targetDir = () => (isRootEmpty() ? props.workspaceRoot! : node()!.path);

          return (
            <div
              class="context-menu"
              style={{ left: `${menu().x}px`, top: `${menu().y}px` }}
              onClick={(e) => e.stopPropagation()}
            >
              <Show when={isFolderTarget()}>
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    const dir = targetDir();
                    setCtx(null);
                    setRenamingPath(null);
                    setInlineError(null);
                    setCreating({ parentDir: dir, isDir: false });
                  }}
                >
                  <span>{props.t.treeNewFile}</span>
                </button>
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    const dir = targetDir();
                    setCtx(null);
                    setRenamingPath(null);
                    setInlineError(null);
                    setCreating({ parentDir: dir, isDir: true });
                  }}
                >
                  <span>{props.t.treeNewFolder}</span>
                </button>
                <div class="menu-sep" />
              </Show>

              <button
                type="button"
                class="menu-item"
                onClick={() => {
                  const p = isRootEmpty() ? props.workspaceRoot! : node()!.path;
                  setCtx(null);
                  api.revealInExplorer(p).catch(() => {});
                }}
              >
                <span>{props.t.treeRevealExplorer}</span>
              </button>

              <Show when={!isRootEmpty()}>
                <div class="menu-sep" />
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    setTreeClip({ path: node()!.path, isCut: true });
                    setCtx(null);
                  }}
                >
                  <span>{props.t.cmdCut}</span>
                </button>
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    setTreeClip({ path: node()!.path, isCut: false });
                    setCtx(null);
                  }}
                >
                  <span>{props.t.cmdCopy}</span>
                </button>
              </Show>

              {/* 粘贴仅在已有复制/剪切内容且右键目标为文件夹或根目录空白处时显示 */}
              <Show when={treeClip() && isFolderTarget()}>
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    const dir = targetDir();
                    setCtx(null);
                    handlePaste(dir);
                  }}
                >
                  <span>{props.t.cmdPaste}</span>
                </button>
              </Show>

              <Show when={!isRootEmpty()}>
                <div class="menu-sep" />
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    const p = node()!.path;
                    setCtx(null);
                    api.writeClipboard(p).catch(() => {});
                  }}
                >
                  <span>{props.t.treeCopyPath}</span>
                </button>
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    const rel = getRelativePath(node()!.path);
                    setCtx(null);
                    api.writeClipboard(rel).catch(() => {});
                  }}
                >
                  <span>{props.t.treeCopyRelPath}</span>
                </button>
                <div class="menu-sep" />
                <button
                  type="button"
                  class="menu-item"
                  onClick={() => {
                    const p = node()!.path;
                    setCtx(null);
                    setCreating(null);
                    setInlineError(null);
                    setRenamingPath(p);
                  }}
                >
                  <span>{props.t.treeRename}</span>
                </button>
                <button
                  type="button"
                  class="menu-item danger"
                  onClick={() => {
                    const target = node()!;
                    setCtx(null);
                    setPendingDelete(target);
                  }}
                >
                  <span>{props.t.treeDelete}</span>
                </button>
              </Show>
            </div>
          );
        }}
      </Show>

      {/* 删除二次确认轻浮层 */}
      <Show when={pendingDelete()}>
        {(target) => (
          <div
            style={{
              position: "fixed",
              inset: "0",
              "z-index": "80",
              background: "rgba(0, 0, 0, 0.42)",
              "backdrop-filter": "blur(2px)",
              display: "flex",
              "align-items": "center",
              "justify-content": "center",
            }}
            onClick={() => setPendingDelete(null)}
          >
            <div
              class="confirm-dialog"
              style={{
                display: "block",
                width: "min(360px, 88vw)",
                "border-radius": "12px",
                border: "1px solid var(--border-subtle)",
                background: "var(--surface-2)",
                "box-shadow": "0 24px 64px rgba(0, 0, 0, 0.48)",
              }}
              onClick={(e) => e.stopPropagation()}
            >
              <div class="settings-header">
                <span>{props.t.treeDelete}</span>
              </div>
              <div class="confirm-body">
                <div>{props.t.treeDeleteConfirm(target().name)}</div>
              </div>
              <div class="confirm-actions">
                <button
                  type="button"
                  class="btn-secondary"
                  onClick={() => setPendingDelete(null)}
                >
                  {props.t.confirmCancel}
                </button>
                <button
                  type="button"
                  class="btn-danger"
                  onClick={handleConfirmDelete}
                >
                  {props.t.treeDelete}
                </button>
              </div>
            </div>
          </div>
        )}
      </Show>
    </aside>
  );
}
