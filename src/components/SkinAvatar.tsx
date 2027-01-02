import { useEffect, useMemo, useState } from "react";
import { useAvatarHatMode } from "../shell/avatarHatPreference";
import { getDefaultSkinUrl, pickDefaultSkinVariant } from "../utils/defaultSkin";
import {
  getCachedFlatSkinHeadAvatar,
  getCachedSkinHeadAvatar,
  isSkinTextureUrl,
  renderFlatSkinHeadAvatar,
  renderSkinHeadAvatar,
} from "../utils/skinAvatar";

interface SkinAvatarProps {
  /** 原始皮肤贴图（data URL 或图片地址）；为空或占位图时自动用内置 Steve/Alex 皮肤渲染 */
  skin?: string | null;
  /** 是否为后端回退占位图 */
  fallback?: boolean;
  /** 账号 ID 或玩家名，用于稳定决定默认皮肤（Steve / Alex） */
  seed?: string;
  /** 渲染模式：默认 3D 头部；`fill` 为零边距满铺 2D 像素头像 */
  fit?: "3d" | "fill";
  className?: string;
  alt?: string;
}

/** 玩家皮肤头像组件：支持 3D 头部与零边距满铺 2D 像素头像两种模式，实时响应帽子层显示设置。 */
export default function SkinAvatar({
  skin,
  fallback = false,
  seed = "",
  fit = "3d",
  className,
  alt = "",
}: SkinAvatarProps) {
  const hatMode = useAvatarHatMode();
  const skinSource = useMemo(() => {
    if (!fallback && isSkinTextureUrl(skin)) return skin;
    return getDefaultSkinUrl(pickDefaultSkinVariant(seed));
  }, [skin, fallback, seed]);

  const readCache = (src: string) =>
    fit === "fill" ? getCachedFlatSkinHeadAvatar(src, hatMode) : getCachedSkinHeadAvatar(src);
  const renderAvatar = (src: string) =>
    fit === "fill" ? renderFlatSkinHeadAvatar(src, hatMode) : renderSkinHeadAvatar(src);

  const [rendered, setRendered] = useState<string>(() =>
    skinSource ? (readCache(skinSource) ?? "") : "",
  );

  useEffect(() => {
    if (!skinSource) return;
    const hit = readCache(skinSource);
    if (hit) {
      setRendered(hit);
      return;
    }
    let cancelled = false;
    void renderAvatar(skinSource)
      .then((url) => {
        if (!cancelled) setRendered(url);
      })
      .catch(() => {
        // 自定义皮肤加载失败时退回默认 Steve/Alex 皮肤再渲染一次
        const defaultUrl = getDefaultSkinUrl(pickDefaultSkinVariant(seed));
        if (!defaultUrl || defaultUrl === skinSource) return;
        return renderAvatar(defaultUrl).then((url) => {
          if (!cancelled) setRendered(url);
        });
      });
    return () => {
      cancelled = true;
    };
  }, [skinSource, seed, fit, hatMode]);

  if (!rendered) {
    return <span className={className} aria-hidden="true" />;
  }

  return <img className={className} src={rendered} alt={alt} draggable={false} />;
}
