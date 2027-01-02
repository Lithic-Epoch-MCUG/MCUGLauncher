import { useEffect, useMemo, useRef, useState } from "react";
import { EditorContent, useEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import ImageExtension from "@tiptap/extension-image";
import LinkExtension from "@tiptap/extension-link";
import Placeholder from "@tiptap/extension-placeholder";
import { marked } from "marked";
import TurndownService from "turndown";
import { useToast } from "../../shell/toast";
import "./RichMarkdownEditor.css";

function createTurndown(): TurndownService {
  const td = new TurndownService({
    headingStyle: "atx",
    codeBlockStyle: "fenced",
    bulletListMarker: "-",
    emDelimiter: "*",
    strongDelimiter: "**",
    hr: "---",
  });

  td.addRule("strikethrough", {
    filter: ["del", "s", "strike"] as unknown as TurndownService.Filter,
    replacement: (content) => (content ? `~~${content}~~` : ""),
  });

  td.addRule("fencedCodeBlockWithLang", {
    filter: (node) =>
      node.nodeName === "PRE" &&
      Boolean(node.firstChild && node.firstChild.nodeName === "CODE"),
    replacement: (_content, node) => {
      const codeEl = node.firstChild as HTMLElement;
      const cls = codeEl.getAttribute("class") || "";
      const langMatch = cls.match(/language-([\w-]+)/);
      const lang = langMatch ? langMatch[1] : "";
      const codeText = codeEl.textContent || "";
      return `\n\n\`\`\`${lang}\n${codeText.replace(/\n$/, "")}\n\`\`\`\n\n`;
    },
  });

  return td;
}

function markdownToHtml(md: string): string {
  const trimmed = md.trim();
  if (!trimmed) return "";
  return marked.parse(trimmed, { gfm: true, breaks: true, async: false }) as string;
}

/* ---------- Lucide 风格 24x24 矢量图标（对齐 MCUG-Website 工具栏） ---------- */

function Icon({ children, className = "rme-ico" }: { children: React.ReactNode; className?: string }) {
  return (
    <svg
      className={className}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  );
}

const UndoIcon = () => (
  <Icon>
    <path d="M9 14 4 9l5-5" />
    <path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11" />
  </Icon>
);

const RedoIcon = () => (
  <Icon>
    <path d="m15 14 5-5-5-5" />
    <path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13" />
  </Icon>
);

const PilcrowIcon = () => (
  <Icon>
    <path d="M13 4v16" />
    <path d="M17 4v16" />
    <path d="M19 4H9.5a4.5 4.5 0 0 0 0 9H13" />
  </Icon>
);

const H2Icon = () => (
  <Icon>
    <path d="M4 12h8" />
    <path d="M4 18V6" />
    <path d="M12 18V6" />
    <path d="M21 18h-4c0-4 4-3 4-6 0-1.5-2-2.5-4-1" />
  </Icon>
);

const H3Icon = () => (
  <Icon>
    <path d="M4 12h8" />
    <path d="M4 18V6" />
    <path d="M12 18V6" />
    <path d="M17.5 10.5c1.7-1 3.5 0 3.5 1.5a2 2 0 0 1-2 2" />
    <path d="M17 17.5c2 1.5 4 .3 4-1.5a2 2 0 0 0-2-2" />
  </Icon>
);

const BoldIcon = () => (
  <Icon>
    <path d="M6 12h9a4 4 0 0 1 0 8H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h7a4 4 0 0 1 0 8" />
  </Icon>
);

const ItalicIcon = () => (
  <Icon>
    <line x1="19" x2="10" y1="4" y2="4" />
    <line x1="14" x2="5" y1="20" y2="20" />
    <line x1="15" x2="9" y1="4" y2="20" />
  </Icon>
);

const StrikeIcon = () => (
  <Icon>
    <path d="M16 4H9a3 3 0 0 0-2.83 4" />
    <path d="M14 12a4 4 0 0 1 0 8H6" />
    <line x1="4" x2="20" y1="12" y2="12" />
  </Icon>
);

const CodeIcon = () => (
  <Icon>
    <polyline points="16 18 22 12 16 6" />
    <polyline points="8 6 2 12 8 18" />
  </Icon>
);

const Code2Icon = ({ className = "rme-ico" }: { className?: string }) => (
  <Icon className={className}>
    <path d="m18 16 4-4-4-4" />
    <path d="m6 8-4 4 4 4" />
    <path d="m14.5 4-5 16" />
  </Icon>
);

const ListIcon = () => (
  <Icon>
    <path d="M3 12h.01" />
    <path d="M3 18h.01" />
    <path d="M3 6h.01" />
    <path d="M8 12h13" />
    <path d="M8 18h13" />
    <path d="M8 6h13" />
  </Icon>
);

const ListOrderedIcon = () => (
  <Icon>
    <path d="M10 12h11" />
    <path d="M10 18h11" />
    <path d="M10 6h11" />
    <path d="M4 10h2" />
    <path d="M4 6h1v4" />
    <path d="M6 18H4c0-1 2-2 2-3s-1-1.5-2-1" />
  </Icon>
);

const QuoteBlockIcon = () => (
  <Icon>
    <path d="M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z" />
    <path d="M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z" />
  </Icon>
);

const FileCodeIcon = () => (
  <Icon>
    <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" />
    <path d="M14 2v4a2 2 0 0 0 2 2h4" />
    <path d="m10 13-2 2 2 2" />
    <path d="m14 17 2-2-2-2" />
  </Icon>
);

const MinusIcon = () => (
  <Icon>
    <path d="M5 12h14" />
  </Icon>
);

const Link2Icon = () => (
  <Icon>
    <path d="M9 17H7A5 5 0 0 1 7 7h2" />
    <path d="M15 7h2a5 5 0 1 1 0 10h-2" />
    <line x1="8" x2="16" y1="12" y2="12" />
  </Icon>
);

const ImagePlusIcon = ({ className = "rme-ico" }: { className?: string }) => (
  <Icon className={className}>
    <path d="M16 5h6" />
    <path d="M19 2v6" />
    <path d="M21 11.5V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7.5" />
    <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />
    <circle cx="9" cy="9" r="2" />
  </Icon>
);

const Wand2Icon = ({ className = "rme-ico-sm" }: { className?: string }) => (
  <Icon className={className}>
    <path d="m21.64 3.64-1.28-1.28a1.21 1.21 0 0 0-1.72 0L2.36 18.64a1.21 1.21 0 0 0 0 1.72l1.28 1.28a1.2 1.2 0 0 0 1.72 0L21.64 5.36a1.2 1.2 0 0 0 0-1.72" />
    <path d="m14 7 3 3" />
    <path d="M5 6v4" />
    <path d="M19 14v4" />
    <path d="M10 2v2" />
    <path d="M7 8H3" />
    <path d="M21 16h-4" />
    <path d="M11 3H9" />
  </Icon>
);

export interface RichMarkdownEditorProps {
  value: string;
  onChange: (markdown: string) => void;
  placeholder?: string;
}

type InlinePopover = "link" | "image" | null;

/** 对齐 MCUG-Website 的 Word 式真所见即所得富文本编辑器（Tiptap + Markdown 源码双向同步）。 */
export function RichMarkdownEditor({
  value,
  onChange,
  placeholder = "像在 Word 中一样直接输入正文，点击上方按钮切换标题、加粗、列表、引用或插入图片...",
}: RichMarkdownEditorProps) {
  const { notify } = useToast();
  const [mode, setMode] = useState<"visual" | "source">("visual");
  const [popover, setPopover] = useState<InlinePopover>(null);
  const [linkUrl, setLinkUrl] = useState("");
  const [imageUrl, setImageUrl] = useState("");
  const [imageAlt, setImageAlt] = useState("");
  const [, setSelectionTick] = useState(0);

  const turndown = useMemo(() => createTurndown(), []);
  const lastSyncedMdRef = useRef<string>(value);
  const popoverInputRef = useRef<HTMLInputElement>(null);

  const editor = useEditor({
    immediatelyRender: false,
    extensions: [
      StarterKit.configure({
        heading: { levels: [2, 3, 4] },
      }),
      LinkExtension.configure({
        openOnClick: false,
        autolink: true,
        HTMLAttributes: {
          class: "rme-link",
        },
      }),
      ImageExtension.configure({
        HTMLAttributes: {
          class: "rme-inline-img",
        },
      }),
      Placeholder.configure({
        placeholder,
      }),
    ],
    content: markdownToHtml(value),
    editorProps: {
      attributes: {
        class: "rme-tiptap",
      },
      handlePaste: (_view, event) => {
        const items = Array.from(event.clipboardData?.items || []);
        const hasImageFile = items.some(
          (item) => item.kind === "file" && item.type.startsWith("image/"),
        );
        if (hasImageFile) {
          event.preventDefault();
          notify("客户端暂不支持直接粘贴本地截图，请点击工具栏「插图」粘贴图片链接");
          return true;
        }
        return false;
      },
    },
    onUpdate: ({ editor: ed }) => {
      const md = ed.isEmpty ? "" : turndown.turndown(ed.getHTML()).trim();
      lastSyncedMdRef.current = md;
      onChange(md);
    },
    onSelectionUpdate: () => {
      setSelectionTick((n) => n + 1);
    },
    onTransaction: () => {
      setSelectionTick((n) => n + 1);
    },
  });

  useEffect(() => {
    if (!editor) return;
    if (value === lastSyncedMdRef.current) return;
    lastSyncedMdRef.current = value;
    editor.commands.setContent(markdownToHtml(value), { emitUpdate: false });
  }, [value, editor]);

  useEffect(() => {
    if (!popover) return;
    const raf = window.requestAnimationFrame(() => {
      popoverInputRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [popover]);

  function switchMode(nextMode: "visual" | "source") {
    if (nextMode === mode) return;
    setPopover(null);
    if (nextMode === "visual" && editor) {
      lastSyncedMdRef.current = value;
      editor.commands.setContent(markdownToHtml(value), { emitUpdate: false });
    }
    setMode(nextMode);
  }

  function openLinkPopover() {
    if (!editor) return;
    if (popover === "link") {
      setPopover(null);
      return;
    }
    const prevUrl = (editor.getAttributes("link").href as string | undefined) || "";
    setLinkUrl(prevUrl || "https://");
    setPopover("link");
  }

  function applyLink() {
    if (!editor) return;
    const trimmed = linkUrl.trim();
    if (!trimmed || trimmed === "https://") {
      editor.chain().focus().extendMarkRange("link").unsetLink().run();
    } else {
      editor.chain().focus().extendMarkRange("link").setLink({ href: trimmed }).run();
    }
    setPopover(null);
  }

  function removeLink() {
    if (!editor) return;
    editor.chain().focus().extendMarkRange("link").unsetLink().run();
    setPopover(null);
  }

  function openImagePopover() {
    if (popover === "image") {
      setPopover(null);
      return;
    }
    setImageUrl("");
    setImageAlt("");
    setPopover("image");
  }

  function applyImage() {
    if (!editor) return;
    const trimmed = imageUrl.trim();
    if (!trimmed) {
      setPopover(null);
      return;
    }
    const resolved = trimmed.startsWith("/") ? `https://www.mcug.cn${trimmed}` : trimmed;
    editor.chain().focus().setImage({ src: resolved, alt: imageAlt.trim() || "图片" }).run();
    setPopover(null);
    setImageUrl("");
    setImageAlt("");
  }

  return (
    <div className="rme-root">
      {/* 吸顶 Word 风格可视化工具栏（复刻 MCUG-Website） */}
      <div className="rme-toolbar">
        <div className="rme-toolbar-left">
          {mode === "visual" && editor ? (
            <>
              <button
                type="button"
                className="rme-btn"
                data-tip="撤销 (Ctrl+Z)"
                aria-label="撤销"
                disabled={!editor.can().undo()}
                onClick={() => editor.chain().focus().undo().run()}
              >
                <UndoIcon />
              </button>
              <button
                type="button"
                className="rme-btn"
                data-tip="重做 (Ctrl+Y)"
                aria-label="重做"
                disabled={!editor.can().redo()}
                onClick={() => editor.chain().focus().redo().run()}
              >
                <RedoIcon />
              </button>

              <span className="rme-sep" aria-hidden="true" />

              <button
                type="button"
                className={`rme-btn${editor.isActive("paragraph") && !editor.isActive("heading") ? " is-active" : ""}`}
                data-tip="普通正文"
                aria-label="普通正文"
                onClick={() => editor.chain().focus().setParagraph().run()}
              >
                <PilcrowIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("heading", { level: 2 }) ? " is-active" : ""}`}
                data-tip="二级标题"
                aria-label="二级标题"
                onClick={() => editor.chain().focus().toggleHeading({ level: 2 }).run()}
              >
                <H2Icon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("heading", { level: 3 }) ? " is-active" : ""}`}
                data-tip="三级标题"
                aria-label="三级标题"
                onClick={() => editor.chain().focus().toggleHeading({ level: 3 }).run()}
              >
                <H3Icon />
              </button>

              <span className="rme-sep" aria-hidden="true" />

              <button
                type="button"
                className={`rme-btn${editor.isActive("bold") ? " is-active" : ""}`}
                data-tip="加粗 (Ctrl+B)"
                aria-label="加粗"
                onClick={() => editor.chain().focus().toggleBold().run()}
              >
                <BoldIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("italic") ? " is-active" : ""}`}
                data-tip="斜体 (Ctrl+I)"
                aria-label="斜体"
                onClick={() => editor.chain().focus().toggleItalic().run()}
              >
                <ItalicIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("strike") ? " is-active" : ""}`}
                data-tip="删除线"
                aria-label="删除线"
                onClick={() => editor.chain().focus().toggleStrike().run()}
              >
                <StrikeIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("code") ? " is-active" : ""}`}
                data-tip="行内代码"
                aria-label="行内代码"
                onClick={() => editor.chain().focus().toggleCode().run()}
              >
                <CodeIcon />
              </button>

              <span className="rme-sep" aria-hidden="true" />

              <button
                type="button"
                className={`rme-btn${editor.isActive("bulletList") ? " is-active" : ""}`}
                data-tip="无序列表"
                aria-label="无序列表"
                onClick={() => editor.chain().focus().toggleBulletList().run()}
              >
                <ListIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("orderedList") ? " is-active" : ""}`}
                data-tip="有序列表"
                aria-label="有序列表"
                onClick={() => editor.chain().focus().toggleOrderedList().run()}
              >
                <ListOrderedIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("blockquote") ? " is-active" : ""}`}
                data-tip="引用块"
                aria-label="引用块"
                onClick={() => editor.chain().focus().toggleBlockquote().run()}
              >
                <QuoteBlockIcon />
              </button>
              <button
                type="button"
                className={`rme-btn${editor.isActive("codeBlock") ? " is-active" : ""}`}
                data-tip="代码块"
                aria-label="代码块"
                onClick={() => editor.chain().focus().toggleCodeBlock().run()}
              >
                <FileCodeIcon />
              </button>
              <button
                type="button"
                className="rme-btn"
                data-tip="分割线"
                aria-label="分割线"
                onClick={() => editor.chain().focus().setHorizontalRule().run()}
              >
                <MinusIcon />
              </button>

              <span className="rme-sep" aria-hidden="true" />

              <button
                type="button"
                className={`rme-btn${editor.isActive("link") || popover === "link" ? " is-active" : ""}`}
                data-tip="插入 / 修改链接"
                aria-label="插入链接"
                onClick={openLinkPopover}
              >
                <Link2Icon />
              </button>
              <button
                type="button"
                className={`rme-btn is-image-btn${popover === "image" ? " is-active" : ""}`}
                data-tip="插入图片链接"
                aria-label="插入图片"
                onClick={openImagePopover}
              >
                <ImagePlusIcon className="rme-ico rme-ico-accent" />
                <span>插图</span>
              </button>
            </>
          ) : (
            <div className="rme-source-hint">
              <Code2Icon className="rme-ico rme-ico-accent" />
              <span>Markdown 源代码模式（修改后切回「可视化」自动同步）</span>
            </div>
          )}
        </div>

        {/* 右侧：可视化 / Markdown 源码 切换 */}
        <div className="rme-mode-switch" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={mode === "visual"}
            className={`rme-mode-btn${mode === "visual" ? " is-active" : ""}`}
            onClick={() => switchMode("visual")}
          >
            <Wand2Icon className="rme-ico-sm" />
            <span>可视化</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "source"}
            className={`rme-mode-btn${mode === "source" ? " is-active" : ""}`}
            onClick={() => switchMode("source")}
          >
            <Code2Icon className="rme-ico-sm" />
            <span>Markdown 源码</span>
          </button>
        </div>
      </div>

      {/* 轻量行内浮条：插入链接 / 插入图片（避免 WebView 原生 prompt 弹窗） */}
      {popover === "link" && mode === "visual" ? (
        <div className="rme-popover">
          <input
            ref={popoverInputRef}
            type="url"
            className="rme-popover-input"
            value={linkUrl}
            placeholder="https://www.mcug.cn/..."
            onChange={(event) => setLinkUrl(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                applyLink();
              } else if (event.key === "Escape") {
                setPopover(null);
              }
            }}
          />
          <button type="button" className="rme-popover-btn is-primary" onClick={applyLink}>
            确定
          </button>
          {editor?.isActive("link") ? (
            <button type="button" className="rme-popover-btn is-danger" onClick={removeLink}>
              取消链接
            </button>
          ) : null}
          <button type="button" className="rme-popover-btn" onClick={() => setPopover(null)}>
            取消
          </button>
        </div>
      ) : null}

      {popover === "image" && mode === "visual" ? (
        <div className="rme-popover">
          <input
            ref={popoverInputRef}
            type="url"
            className="rme-popover-input"
            value={imageUrl}
            placeholder="输入图片链接（https://... 或 /res/...）"
            onChange={(event) => setImageUrl(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                applyImage();
              } else if (event.key === "Escape") {
                setPopover(null);
              }
            }}
          />
          <input
            type="text"
            className="rme-popover-input is-alt"
            value={imageAlt}
            placeholder="图片说明（可选）"
            onChange={(event) => setImageAlt(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                applyImage();
              } else if (event.key === "Escape") {
                setPopover(null);
              }
            }}
          />
          <button type="button" className="rme-popover-btn is-primary" onClick={applyImage}>
            插入图片
          </button>
          <button type="button" className="rme-popover-btn" onClick={() => setPopover(null)}>
            取消
          </button>
        </div>
      ) : null}

      {/* 编辑主体区 */}
      {mode === "visual" ? (
        <div className="rme-visual-wrap">
          <EditorContent editor={editor} />
          <div className="rme-foot-visual">
            <span>{value.length} 字</span>
          </div>
        </div>
      ) : (
        <div className="rme-source-wrap">
          <textarea
            className="rme-source-textarea"
            rows={16}
            value={value}
            placeholder="在此查看或直接编辑 Markdown 源代码..."
            onChange={(event) => onChange(event.target.value)}
          />
          <div className="rme-foot-source">
            <span>标准 GFM Markdown 源码</span>
            <span>{value.length} 字符</span>
          </div>
        </div>
      )}
    </div>
  );
}
