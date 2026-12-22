import { AppInput } from '../../components/AppInput';
import SvgIcon from '../../components/SvgIcon';
import cubeIcon from '../../assets/icons/ui/cube.svg';
import chevronLeftIcon from '../../assets/icons/ui/chevron-left.svg';
import chevronRightIcon from '../../assets/icons/ui/chevron-right.svg';
import closeIcon from '../../assets/icons/ui/close.svg';
import { useI18n } from '../../i18n';
import { LOADER_CONFLICTS, LOADER_DEFS, type LoaderDef } from './loaders';

export interface LoaderRow extends LoaderDef {
    versions: string[];
    loading?: boolean;
    failed?: boolean;
}

interface VanillaInstallPageProps {
    /** 选中的原版版本号，例如 1.21.1 */
    minecraft: string;
    /** 用户手动输入的自定义实例名；为空时展示并使用 defaultInstanceName */
    instanceName: string;
    /** 按原版版本与已选加载器自动生成的默认实例名 */
    defaultInstanceName: string;
    onInstanceNameChange?: (name: string) => void;
    loading: boolean;
    rows: LoaderRow[];
    pickLoader: Record<string, string>;
    openPick: string | null;
    onOpenPickChange: (key: string | null) => void;
    onPickVersion: (key: string, version: string) => void;
    onClearLoader: (key: string) => void;
    onBack: () => void;
}

/** 原版安装页：实例图标 + 名称输入 + 各加载器抽屉。 */
export default function VanillaInstallPage({
    minecraft,
    instanceName,
    defaultInstanceName,
    onInstanceNameChange,
    loading,
    rows,
    pickLoader,
    openPick,
    onOpenPickChange,
    onPickVersion,
    onClearLoader,
    onBack,
}: VanillaInstallPageProps) {
    const { t } = useI18n();
    return (
        <div className="vd-page">
            <button type="button" className="vd-back" onClick={onBack}>
                <SvgIcon src={chevronLeftIcon} />
                {t('download.vanilla.backToList')}
            </button>

            <div className="vd-head">
                <div className="vd-icon" aria-hidden="true">
                    <SvgIcon src={cubeIcon} className="vd-cube" />
                </div>
                <AppInput
                    className="vd-name"
                    aria-label={t('download.vanilla.instanceNameAria')}
                    placeholder={defaultInstanceName}
                    value={instanceName}
                    readOnly={!onInstanceNameChange}
                    onChange={(event) => onInstanceNameChange?.(event.target.value)}
                />
            </div>

            <p className="muted">
                {loading
                    ? t('download.vanilla.loadingLoaders')
                    : t('download.vanilla.chooseLoaderHint', { mc: minecraft })}
            </p>

            <div className="vn-drawers">
                {rows.map((row) => {
                    const rowLoading = Boolean(row.loading);
                    const empty = !rowLoading && row.versions.length === 0;
                    const open = openPick === row.key;
                    const picked = pickLoader[row.key];
                    // 已选的其它加载器与本行冲突时，本行不可选，必须先取消那个加载器
                    const conflict = LOADER_DEFS.find(
                        (def) => pickLoader[def.key] && LOADER_CONFLICTS[row.key]?.includes(def.key)
                    );
                    const blocked = Boolean(conflict) && !picked;
                    const locked = rowLoading || empty || blocked;
                    return (
                        <section key={row.key} className={`vn-drawer${open ? ' open' : ''}`}>
                            <div
                                className={`vn-head vd-loader-head${empty || rowLoading ? ' is-empty' : ''}${
                                    blocked ? ' is-blocked' : ''
                                }`}
                            >
                                <button
                                    type="button"
                                    className="vn-head-main"
                                    aria-expanded={open}
                                    disabled={locked}
                                    onClick={() => onOpenPickChange(open ? null : row.key)}
                                >
                                    <span className="vn-head-title">{row.label}</span>
                                    <span className={`vd-loader-value${blocked ? ' is-blocked' : ''}`}>
                                        {blocked
                                            ? t('download.vanilla.incompatibleWith', { loader: conflict?.label ?? '' })
                                            : rowLoading
                                              ? t('common.loading')
                                              : row.failed
                                                ? t('download.vanilla.fetchFailed')
                                                : empty
                                                  ? t('common.none')
                                                  : (picked ?? t('download.vanilla.chooseVersion'))}
                                    </span>
                                </button>
                                <span className="vd-loader-tail">
                                    {picked ? (
                                        <button
                                            type="button"
                                            className="vd-loader-clear"
                                            aria-label={t('download.vanilla.clearLoaderAria', { loader: row.label })}
                                            data-tip={t('download.vanilla.clearLoaderAria', { loader: row.label })}
                                            onClick={() => onClearLoader(row.key)}
                                        >
                                            <SvgIcon src={closeIcon} />
                                        </button>
                                    ) : null}
                                    {locked ? null : (
                                        <SvgIcon src={chevronRightIcon} className="vn-chevron" />
                                    )}
                                </span>
                            </div>

                            {locked ? null : (
                                <div className={`vn-collapse${open ? ' open' : ''}`} inert={!open}>
                                    <div className="vn-collapse-inner">
                                        <div className="vn-body vd-versions">
                                            {row.versions.map((version) => (
                                                <button
                                                    key={version}
                                                    type="button"
                                                    className={`section-item vn-item${
                                                        picked === version ? ' selected' : ''
                                                    }`}
                                                    onClick={() => onPickVersion(row.key, version)}
                                                >
                                                    <span className="section-label">{version}</span>
                                                </button>
                                            ))}
                                        </div>
                                    </div>
                                </div>
                            )}
                        </section>
                    );
                })}
            </div>
        </div>
    );
}
