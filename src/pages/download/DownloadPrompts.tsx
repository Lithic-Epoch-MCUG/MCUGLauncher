import PathPrompt from '../../components/PathPrompt';
import { useI18n } from '../../i18n';

export type PromptKind = 'download';

interface DownloadPromptsProps {
    prompt: PromptKind | null;
    onCancel: () => void;
    onPickDownloadDir: (path: string) => void;
}

/** 下载页的路径输入弹层：选下载目录。 */
export default function DownloadPrompts({ prompt, onCancel, onPickDownloadDir }: DownloadPromptsProps) {
    const { t } = useI18n();
    return (
        <>
            {prompt === 'download' ? (
                <PathPrompt
                    title={t('discover.bookmarks.chooseDirTitle')}
                    label={t('discover.bookmarks.saveLocation')}
                    initial="D:/Downloads"
                    hint={t('discover.bookmarks.saveDirHint')}
                    onCancel={onCancel}
                    onConfirm={onPickDownloadDir}
                />
            ) : null}
        </>
    );
}
