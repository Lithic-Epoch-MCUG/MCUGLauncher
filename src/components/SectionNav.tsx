import type { ReactNode } from "react";
import jumpIcon from "../assets/icons/ui/jump.svg";
import SvgIcon from "./SvgIcon";
import "./SectionNav.css";

export interface NavItem {
  key: string;
  label: string;
  /** 图标资源路径；不传则只显示文字（例如下载页的分区） */
  icon?: string;
  /** 该条目用于跳转到其他页面，右侧显示跳转箭头，不参与当前分区高亮 */
  jump?: boolean;
}

export type NavGroup = NavItem[] | { title?: string; items: NavItem[] };

interface SectionNavProps {
  /** 按分类分组；支持带小标题的对象形式或纯数组形式 */
  groups: NavGroup[];
  active: string;
  onSelect: (key: string) => void;
  title?: string;
  /** 标题行右侧的紧凑操作按钮（如发现页刷新按钮） */
  titleAction?: ReactNode;
  label: string;
}

/** 左侧分区导航：无边框扁平侧栏 + 分组小标题 + 圆角胶囊高亮选中态。 */
export default function SectionNav({ groups, active, onSelect, title, titleAction, label }: SectionNavProps) {
  return (
    <nav className="section-nav" aria-label={label}>
      {title || titleAction ? (
        <div className="section-head">
          {title ? <h2 className="section-title">{title}</h2> : <span />}
          {titleAction}
        </div>
      ) : null}
      {groups.map((rawGroup, index) => {
        const groupTitle = Array.isArray(rawGroup) ? undefined : rawGroup.title;
        const items = Array.isArray(rawGroup) ? rawGroup : rawGroup.items;
        return (
          <div className={`section-group${groupTitle ? " has-title" : " no-title"}`} key={groupTitle ?? index}>
            {groupTitle ? <div className="section-group-title">{groupTitle}</div> : null}
            {items.map((item) => (
              <button
                key={item.key}
                type="button"
                className={`section-item${item.key === active ? " selected" : ""}${item.jump ? " section-item-jump" : ""}`}
                aria-current={item.key === active ? "true" : undefined}
                data-tip={item.label}
                data-tip-side="right"
                data-tip-if-truncated=""
                onClick={() => onSelect(item.key)}
              >
                {item.icon ? <SvgIcon src={item.icon} className="section-icon" /> : null}
                <span className="section-label-wrap">
                  <span className="section-label" data-tip-truncate-target="">
                    {item.label}
                  </span>
                  <span className="section-label-reserve" aria-hidden="true">
                    {item.label}
                  </span>
                </span>
                {item.jump ? (
                  <span className="section-jump" aria-hidden="true">
                    <SvgIcon src={jumpIcon} className="section-jump-icon" />
                  </span>
                ) : null}
              </button>
            ))}
          </div>
        );
      })}
    </nav>
  );
}
