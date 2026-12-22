import { useEffect, useState } from 'react';
import {
    saveCustomSources as saveCustomSourcesCommand,
    saveSettings as saveSettingsCommand,
    testDataSource as testDataSourceCommand,
    useDataSources as useDataSourcesCommand,
    verifyKey as verifyKeyCommand,
} from '../../api/commands/settings';
import { AppInput } from '../../components/AppInput';
import { useI18n } from '../../i18n';
import type { DataSourceSet } from '../../types/launcher';
import SettingRow from './SettingRow';
import SettingsCard from './SettingsCard';
import { useSettingsData } from './SettingsData';
import SettingHint from './SettingHint';
import { useSettingsStatus } from './useSettingsStatus';

interface CommunitySettingsProps {
    active: boolean;
}

const EMPTY_SOURCES: DataSourceSet = {
    announcements: '',
    servers: '',
    recommendations: '',
    quotes: '',
};

/** 社区：数据源地址与社区身份密钥。 */
export default function CommunitySettings({ active }: CommunitySettingsProps) {
    const { t } = useI18n();
    const { settings, resourceVersions, refreshSettingsResources } = useSettingsData();
    const settingsRevision = resourceVersions.settings?.revision ?? 0;
    const { say } = useSettingsStatus();
    const [sources, setSources] = useState<DataSourceSet>(EMPTY_SOURCES);
    const [anonymous, setAnonymous] = useState(false);
    const [communityKey, setCommunityKey] = useState('');
    const [adminKey, setAdminKey] = useState('');
    const [hydrated, setHydrated] = useState(false);

    useEffect(() => {
        if (hydrated) return;
        setAnonymous(settings.anonymous);
        const custom = settings.customDataSources;
        const hasCustom = Object.values(custom).some((value) => value.length > 0);
        setSources(hasCustom ? custom : settings.dataSources);
        setHydrated(true);
    }, [hydrated, settings]);

    if (!active) return null;

    const testSource = async (label: string, url: string) => {
        if (url.trim().length === 0) {
            say('community:data', t('settings.community.sourceEmpty', { label }));
            return;
        }
        say('community:data', t('settings.community.testingSource', { label }));
        const result = await testDataSourceCommand(label, url.trim());
        say(
            'community:data',
            t('settings.community.testResult', {
                name: result.name,
                status: result.ok ? t('settings.community.testOk') : t('settings.community.testFail'),
                message: result.message,
                ms: result.ms,
            }),
        );
    };

    const saveSources = async (use: boolean) => {
        try {
            const result = await saveCustomSourcesCommand(sources, settingsRevision, use);
            await refreshSettingsResources(result.changed);
            say('community:data', result.message);
        } catch (error) {
            say('community:data', error instanceof Error ? error.message : t('settings.community.saveSourcesFailed'));
        }
    };

    const saveAnonymous = async () => {
        try {
            const result = await saveSettingsCommand(
                { anonymous },
                settingsRevision,
            );
            await refreshSettingsResources(result.changed);
            say('community:identity', result.message);
        } catch (error) {
            say('community:identity', error instanceof Error ? error.message : t('settings.community.saveAnonymousFailed'));
        }
    };

    const verifyKey = async (role: string, key: string, clear?: () => void) => {
        if (key.trim().length === 0) {
            say('community:identity', t('settings.community.enterKey'));
            return;
        }
        say('community:identity', t('settings.community.verifying'));
        const result = await verifyKeyCommand(role, key.trim());
        say('community:identity', result.message);
        if (result.ok && clear) clear();
    };

    return (
        <div className="settings-cards">
            <SettingsCard title={t('settings.community.sourcesCard')}>
                {(
                    [
                        ['announcements', t('settings.community.announcementsLabel'), t('settings.community.announcementsName')],
                        ['servers', t('settings.community.serversLabel'), t('settings.community.serversName')],
                        ['recommendations', t('settings.community.recommendationsLabel'), t('settings.community.recommendationsName')],
                        ['quotes', t('settings.community.quotesLabel'), t('settings.community.quotesName')],
                    ] as const
                ).map(([key, label, shortName]) => (
                    <SettingRow
                        key={key}
                        title={label}
                        control={
                            <div className="setting-control">
                                <AppInput
                                    className="setting-control-input-wide"
                                    value={sources[key]}
                                    onChange={(event) => setSources({ ...sources, [key]: event.target.value })}
                                />
                                <button
                                    type="button"
                                    className="btn ghost"
                                    onClick={() => void testSource(shortName, sources[key])}
                                >
                                    {t('settings.community.testBtn')}
                                </button>
                            </div>
                        }
                    />
                ))}
                <div className="settings-actions">
                    <button type="button" className="btn primary" onClick={() => void saveSources(false)}>
                        {t('settings.community.saveCustom')}
                    </button>
                    <button type="button" className="btn ghost" onClick={() => void saveSources(true)}>
                        {t('settings.community.useCustom')}
                    </button>
                    <button
                        type="button"
                        className="btn ghost"
                        onClick={() =>
                            void useDataSourcesCommand('default', settingsRevision)
                                .then(async (result) => {
                                    await refreshSettingsResources(result.changed);
                                    say('community:data', result.message);
                                })
                                .catch((error) => {
                                    say('community:data', error instanceof Error ? error.message : t('settings.community.switchSourcesFailed'));
                                })
                        }
                    >
                        {t('settings.community.useDefault')}
                    </button>
                </div>
                <p className="setting-subtitle">
                    {settings.dataSourceMode === 'custom'
                        ? t('settings.community.currentModeCustom')
                        : t('settings.community.currentModeDefault')}
                </p>
            </SettingsCard>

            <SettingsCard title={t('settings.community.identityCard')}>
                <SettingRow
                    title={
                        <>
                            {t('settings.community.anonymous')}
                            <SettingHint tip={t('settings.community.anonymousHint')} />
                        </>
                    }
                    control={
                        <div className="setting-control">
                            <button
                                type="button"
                                role="switch"
                                aria-checked={anonymous}
                                aria-label={t('settings.community.anonymous')}
                                className={`switch${anonymous ? ' on' : ''}`}
                                onClick={() => setAnonymous((current) => !current)}
                            >
                                <span className="switch-thumb" />
                            </button>
                            <button
                                type="button"
                                className="btn ghost"
                                onClick={() => void saveAnonymous()}
                            >
                                {t('common.save')}
                            </button>
                        </div>
                    }
                >
                    <span className="setting-subtitle">{t('settings.community.anonymousHint')}</span>
                </SettingRow>

                <SettingRow
                    title={t('settings.community.communityKey')}
                    control={
                        <div className="setting-control">
                            <AppInput
                                className="setting-control-input"
                                type="password"
                                placeholder={t('settings.community.communityKeyPlaceholder')}
                                value={communityKey}
                                onChange={(event) => setCommunityKey(event.target.value)}
                            />
                            <button
                                type="button"
                                className="btn ghost"
                                onClick={() => void verifyKey('community', communityKey, () => setCommunityKey(''))}
                            >
                                {t('settings.community.verifyBtn')}
                            </button>
                        </div>
                    }
                >
                    <span className="setting-subtitle">
                        {settings.hasCommunityKey
                            ? t('settings.community.communityKeySet')
                            : t('settings.community.communityKeyUnset')}
                    </span>
                </SettingRow>

                <SettingRow
                    title={t('settings.community.adminKey')}
                    control={
                        <div className="setting-control">
                            <AppInput
                                className="setting-control-input"
                                type="password"
                                placeholder={t('settings.community.adminKeyPlaceholder')}
                                value={adminKey}
                                onChange={(event) => setAdminKey(event.target.value)}
                            />
                            <button type="button" className="btn ghost" onClick={() => void verifyKey('admin', adminKey)}>
                                {t('settings.community.verifyBtn')}
                            </button>
                        </div>
                    }
                >
                    <span className="setting-subtitle">
                        {settings.hasAdminKey
                            ? t('settings.community.adminKeySet')
                            : t('settings.community.adminKeyUnset')}
                    </span>
                </SettingRow>
            </SettingsCard>
        </div>
    );
}
