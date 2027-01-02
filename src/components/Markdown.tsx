import type { ReactNode } from "react";
import { openExternalUrl } from "../api/shellBridge";
import "./Markdown.css";

export interface MarkdownHeading {
  id: string;
  level: 1 | 2 | 3;
  text: string;
}

interface MarkdownProps {
  text: string;
  variant?: "default" | "article";
}

function isSafeHttpUrl(url: string): boolean {
  return /^https?:\/\//i.test(url.trim());
}

/** 剥离标题里的行内 Markdown 符号，便于目录（TOC）干净显示。 */
function stripInlineMarkup(raw: string): string {
  return raw
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .trim();
}

/** 提取正文中的各级标题，生成与 `<Markdown />` 渲染一致的锚点 ID。 */
export function extractMarkdownHeadings(text: string): MarkdownHeading[] {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const headings: MarkdownHeading[] = [];
  let headingIdx = 0;

  for (const line of lines) {
    if (line.startsWith("### ")) {
      const label = stripInlineMarkup(line.slice(4));
      if (label) headings.push({ id: `md-h-${headingIdx++}`, level: 3, text: label });
    } else if (line.startsWith("## ")) {
      const label = stripInlineMarkup(line.slice(3));
      if (label) headings.push({ id: `md-h-${headingIdx++}`, level: 2, text: label });
    } else if (line.startsWith("# ")) {
      const label = stripInlineMarkup(line.slice(2));
      if (label) headings.push({ id: `md-h-${headingIdx++}`, level: 1, text: label });
    }
  }
  return headings;
}

/** 解析行内 Markdown：图片、外链、加粗、斜体与行内代码。 */
function renderInline(text: string, keyPrefix: string): ReactNode[] {
  const tokenRegex = /!\[([^\]]*)\]\(([^)\s]+)\)|\[([^\]]+)\]\(([^)\s]+)\)|\*\*([^*]+)\*\*|`([^`]+)`|\*([^*]+)\*/g;
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let tokenIndex = 0;

  while ((match = tokenRegex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }
    const key = `${keyPrefix}-t${tokenIndex++}`;
    if (match[2] !== undefined) {
      const alt = match[1];
      const src = match[2].trim();
      if (isSafeHttpUrl(src)) {
        nodes.push(<img key={key} className="md-image" src={src} alt={alt} loading="lazy" />);
      } else {
        nodes.push(alt);
      }
    } else if (match[4] !== undefined) {
      const label = match[3];
      const href = match[4].trim();
      if (isSafeHttpUrl(href)) {
        nodes.push(
          <a
            key={key}
            className="md-link"
            href={href}
            onClick={(event) => {
              event.preventDefault();
              void openExternalUrl(href);
            }}
          >
            {label}
          </a>,
        );
      } else {
        nodes.push(label);
      }
    } else if (match[5] !== undefined) {
      nodes.push(<strong key={key}>{match[5]}</strong>);
    } else if (match[6] !== undefined) {
      nodes.push(<code key={key} className="md-code">{match[6]}</code>);
    } else if (match[7] !== undefined) {
      nodes.push(<em key={key}>{match[7]}</em>);
    }
    lastIndex = match.index + match[0].length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }
  return nodes;
}

/** 轻量 Markdown 渲染：标题（带锚点 ID）、列表、引用、图片、链接与行内样式。 */
export default function Markdown({ text, variant = "default" }: MarkdownProps) {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const blocks: ReactNode[] = [];
  let index = 0;
  let headingIdx = 0;

  while (index < lines.length) {
    const line = lines[index];
    const trimmed = line.trim();
    const key = `md-${index}`;

    if (trimmed.length === 0) {
      index += 1;
      continue;
    }

    const standaloneImg = /^!\[([^\]]*)\]\(([^)\s]+)\)$/.exec(trimmed);
    if (standaloneImg && isSafeHttpUrl(standaloneImg[2])) {
      blocks.push(
        <figure key={key} className="md-figure">
          <img className="md-image" src={standaloneImg[2].trim()} alt={standaloneImg[1]} loading="lazy" />
        </figure>,
      );
      index += 1;
      continue;
    }

    if (line.startsWith("#### ")) {
      blocks.push(<h5 key={key}>{renderInline(line.slice(5), key)}</h5>);
      index += 1;
      continue;
    }
    if (line.startsWith("### ")) {
      const label = stripInlineMarkup(line.slice(4));
      const id = label ? `md-h-${headingIdx++}` : undefined;
      blocks.push(<h4 key={key} id={id}>{renderInline(line.slice(4), key)}</h4>);
      index += 1;
      continue;
    }
    if (line.startsWith("## ")) {
      const label = stripInlineMarkup(line.slice(3));
      const id = label ? `md-h-${headingIdx++}` : undefined;
      blocks.push(<h3 key={key} id={id}>{renderInline(line.slice(3), key)}</h3>);
      index += 1;
      continue;
    }
    if (line.startsWith("# ")) {
      const label = stripInlineMarkup(line.slice(2));
      const id = label ? `md-h-${headingIdx++}` : undefined;
      blocks.push(<h2 key={key} id={id}>{renderInline(line.slice(2), key)}</h2>);
      index += 1;
      continue;
    }
    if (line.startsWith("> ")) {
      blocks.push(<blockquote key={key}>{renderInline(line.slice(2), key)}</blockquote>);
      index += 1;
      continue;
    }
    if (line.startsWith("- ") || line.startsWith("* ")) {
      const items: ReactNode[] = [];
      while (index < lines.length && (lines[index].startsWith("- ") || lines[index].startsWith("* "))) {
        const itemKey = `md-li-${index}`;
        items.push(<li key={itemKey}>{renderInline(lines[index].slice(2), itemKey)}</li>);
        index += 1;
        // 兼容项间带单个空行的松散无序列表
        if (
          index < lines.length
          && lines[index].trim().length === 0
          && index + 1 < lines.length
          && (lines[index + 1].startsWith("- ") || lines[index + 1].startsWith("* "))
        ) {
          index += 1;
        }
      }
      blocks.push(<ul key={key} className="md-list">{items}</ul>);
      continue;
    }

    blocks.push(<p key={key}>{renderInline(line, key)}</p>);
    index += 1;
  }

  return (
    <div className={`markdown${variant === "article" ? " is-article" : ""}`}>
      {blocks}
    </div>
  );
}
