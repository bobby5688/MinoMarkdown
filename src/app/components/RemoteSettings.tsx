import { useState } from 'react'
import { ToggleRow } from './settingsControls'
import { useRemoteViewing, type RemoteViewing } from '../remoteViewing'
import type { Language } from '../i18n'
import './RemoteSettings.css'
import { translate } from '../i18n'
import { isWindows } from '../../core/platform'

/**
 * The Phone Viewing page (T142). It loads only when opened, so its English text lives here and not in the app
 * shell's dictionary (`i18n.ts`), whose entry chunk is at its budget.
 */
const english: Record<string, string> = {
  '开启手机查看': 'Turn On Phone Viewing',
  '同一个 Wi‑Fi 里连上的手机可以阅读下面共享的文件夹，不能修改内容。关闭时 Mino 不监听任何网络端口。': 'Phones connected on the same Wi‑Fi can read the folders shared below, never edit them. While this is off, Mino listens on no network port.',
  '允许手机删除文件': 'Let Phones Delete Files',
  '手机上删除的文件或文件夹会移到这台 Mac 的废纸篓，可以从废纸篓放回': 'A file or folder deleted on a phone goes to this Mac’s Trash, where it can be put back',
  '正在等待局域网连接…': 'Waiting for a local network…',
  '手机连接的地址：': 'Phones connect to: ',
  '共享的文件夹': 'Shared Folders',
  '手机只能看到这里列出的文件夹，看不到其中的隐藏文件和 Mino 文件栏不显示的文件夹': 'Phones see only the folders listed here, and none of their hidden files or the folders the Mino sidebar leaves out',
  '自动共享 Mino 里打开的文件夹': 'Share the Folders Open in Mino',
  '在 Mino 窗口里打开的文件夹，打开期间手机都能看；关掉后手机就看不到了': 'A folder open in a Mino window can be read on phones for as long as it stays open',
  '打开中': 'Open now',
  '还没有共享文件夹': 'No folders are shared yet',
  '移除': 'Remove',
  '添加文件夹…': 'Add Folder…',
  '加入打开的文件夹：': 'Add an open folder: ',
  '连接密码': 'Connection Password',
  '手机在同一个 Wi‑Fi 里会自动找到这台 Mac，第一次连接时输入这个密码，之后自动连接，不用在 Mac 上操作': 'The phone finds this Mac on the same Wi‑Fi by itself; enter this password the first time it connects, and it connects by itself after that, with nothing to do on the Mac',
  '已设置密码': 'A password is set',
  '还没有设置密码，手机连不上': 'No password is set yet, so no phone can connect',
  '新密码（4–64 个字符）': 'New password (4–64 characters)',
  '设置密码': 'Set Password',
  '更换密码': 'Change Password',
  '密码已保存': 'Password saved',
  '已连接的手机': 'Connected Phones',
  '移除后，这台手机立即不能再读取，要重新输入密码才能连接': 'A removed phone can no longer read anything, and must enter the password again to connect',
  '还没有连接过的手机': 'No phones have connected yet',
  '最近连接：': 'Last connected: ',
  '首次连接：': 'First connected: ',
  '开着手机查看时不让 Mac 空闲睡眠': 'Keep the Mac Awake While Phone Viewing Is On',
  '只阻止闲置时自动睡眠；合上屏幕、手动睡眠或电量不足时照常睡眠。默认关闭': 'Stops idle sleep only; closing the lid, choosing Sleep or a low battery still put the Mac to sleep. Off by default',
  '正在阻止空闲睡眠': 'Idle sleep is being prevented',
  '手机查看只在桌面应用中可用。': 'Phone Viewing is available only in the desktop app.',
  '操作没有完成：': 'That did not work: ',
}

/** The messages for the codes the commands return; anything else is shown as it came. */
const errors: Record<string, [string, string]> = {
  REMOTE_OFF: ['先开启手机查看', 'Turn on Phone Viewing first'],
  REMOTE_KEYCHAIN: ['不能读写钥匙串里的证书私钥，请在“钥匙串访问”允许 Mino 后再试', 'The certificate key in the Keychain could not be used. Allow Mino in Keychain Access and try again'],
  TOO_MANY_SHARES: ['最多共享 32 个文件夹', 'At most 32 folders can be shared'],
  NOT_FOUND: ['文件夹已经不在原来的位置', 'The folder is no longer where it was'],
  INVALID_PATH: ['只能共享文件夹', 'Only folders can be shared'],
  OUT_OF_SCOPE: ['这个文件夹已经不在 Mino 里打开', 'That folder is no longer open in Mino'],
  INVALID_PASSWORD: ['密码要有 4 到 64 个字符，不能含换行等控制字符', 'The password must be 4 to 64 characters, with no line breaks or other control characters'],
  POWER_FAILED: ['macOS 没有接受防止睡眠的请求', 'macOS did not accept the request to stay awake'],
}

function localize(language: Language) {
  return (text: string, values: Record<string, string | number> = {}) => (language === 'en-US' ? english[text] ?? text : text).replace(/\{(\w+)\}/g, (whole, key: string) => String(values[key] ?? whole))
}

function when(seconds: number, language: Language) {
  return seconds > 0 ? new Date(seconds * 1000).toLocaleString(language, { dateStyle: 'medium', timeStyle: 'short' }) : '—'
}

/** Windows has no phone viewing yet (`windowsWords.ts` holds the sentence). */
export function RemoteSettings(props: Parameters<typeof RemoteViewingSettings>[0]) {
  return isWindows ? <div className="settings-section-heading"><small>{translate('NO_PHONE', props.language)}</small></div> : <RemoteViewingSettings {...props} />
}

function RemoteViewingSettings({ language }: { language: Language }) {
  return <RemoteSettingsView language={language} remote={useRemoteViewing()} />
}

export function RemoteSettingsView({ language, remote }: { language: Language; remote: RemoteViewing }) {
  const t = localize(language)
  const { view, busy } = remote
  const [password, setPassword] = useState('')
  const [saved, setSaved] = useState(false)
  if (!remote.available) return <p className="settings-note">{t('手机查看只在桌面应用中可用。')}</p>
  if (!view) return null
  const running = view.status.running
  const error = remote.error && (errors[remote.error]?.[language === 'en-US' ? 1 : 0] ?? remote.error)
  const savePassword = async () => {
    if (await remote.setPassword(password)) { setPassword(''); setSaved(true) }
  }
  return <div className="remote-settings">
    <ToggleRow title={t('开启手机查看')} note={t('同一个 Wi‑Fi 里连上的手机可以阅读下面共享的文件夹，不能修改内容。关闭时 Mino 不监听任何网络端口。')} checked={view.enabled} onChange={(checked) => void remote.setEnabled(checked)} />
    {view.enabled && <p className="settings-note remote-address" role="status">{running ? `${t('手机连接的地址：')}${view.status.addresses.map((address) => address.includes(':') ? `[${address}]:${view.status.port}` : `${address}:${view.status.port}`).join('  ')}` : t('正在等待局域网连接…')}</p>}
    {error && <p className="settings-note remote-error" role="alert">{t('操作没有完成：')}{error}</p>}

    <div className="settings-section-heading"><strong>{t('连接密码')}</strong><small>{t('手机在同一个 Wi‑Fi 里会自动找到这台 Mac，第一次连接时输入这个密码，之后自动连接，不用在 Mac 上操作')}</small></div>
    <p className={view.passwordSet ? 'settings-note' : 'settings-note remote-error'} role="status">{saved ? t('密码已保存') : view.passwordSet ? t('已设置密码') : t('还没有设置密码，手机连不上')}</p>
    <form className="settings-model-tools remote-password" onSubmit={(event) => { event.preventDefault(); void savePassword() }}>
      <input type="password" value={password} autoComplete="new-password" maxLength={64} placeholder={t('新密码（4–64 个字符）')} aria-label={t('连接密码')} onChange={(event) => { setPassword(event.target.value); setSaved(false) }} />
      <button type="submit" disabled={busy || [...password].length < 4}>{view.passwordSet ? t('更换密码') : t('设置密码')}</button>
    </form>

    <div className="settings-section-heading"><strong>{t('共享的文件夹')}</strong><small>{t('手机只能看到这里列出的文件夹，看不到其中的隐藏文件和 Mino 文件栏不显示的文件夹')}</small></div>
    <ToggleRow title={t('自动共享 Mino 里打开的文件夹')} note={t('在 Mino 窗口里打开的文件夹，打开期间手机都能看；关掉后手机就看不到了')} checked={view.shareOpen} onChange={(checked) => void remote.setShareOpen(checked)} />
    {view.folders.length === 0 && !(view.shareOpen && view.openFolders.length > 0) && <p className="settings-note">{t('还没有共享文件夹')}</p>}
    <ul className="remote-list" aria-label={t('共享的文件夹')}>
      {view.folders.map((folder) => <li key={folder.id}><span><strong>{folder.name}</strong><small title={folder.path}>{folder.path}</small></span><button type="button" disabled={busy} onClick={() => void remote.unshareFolder(folder.id)}>{t('移除')}</button></li>)}
      {view.shareOpen && view.openFolders.map((folder) => <li key={folder.id} className="is-open"><span><strong>{folder.name}</strong><small title={folder.path}>{t('打开中')} · {folder.path}</small></span></li>)}
    </ul>
    <div className="settings-model-tools remote-add">
      {!view.shareOpen && view.openFolders.length > 0 && <span>{t('加入打开的文件夹：')}{view.openFolders.map((folder) => <button key={folder.id} type="button" disabled={busy} title={folder.path} onClick={() => void remote.shareOpenFolder(folder.id)}>{folder.name}</button>)}</span>}
      <button type="button" disabled={busy} onClick={() => void remote.pickFolder()}>{t('添加文件夹…')}</button>
    </div>

    <div className="settings-section-heading"><strong>{t('已连接的手机')}</strong><small>{t('移除后，这台手机立即不能再读取，要重新输入密码才能连接')}</small></div>
    {view.devices.length === 0 && <p className="settings-note">{t('还没有连接过的手机')}</p>}
    <ul className="remote-list" aria-label={t('已连接的手机')}>
      {view.devices.map((device) => <li key={device.id}><span><strong>{device.name}</strong><small>{t('最近连接：')}{when(device.lastSeen, language)} · {t('首次连接：')}{when(device.pairedAt, language)}</small></span><button type="button" disabled={busy} onClick={() => void remote.removeDevice(device.id)}>{t('移除')}</button></li>)}
    </ul>

    <div className="settings-section-heading" />
    <ToggleRow title={t('开着手机查看时不让 Mac 空闲睡眠')} note={view.awakeHeld ? t('正在阻止空闲睡眠') : t('只阻止闲置时自动睡眠；合上屏幕、手动睡眠或电量不足时照常睡眠。默认关闭')} checked={view.keepAwake} onChange={(checked) => void remote.setKeepAwake(checked)} />
    <ToggleRow title={t('允许手机删除文件')} note={t('手机上删除的文件或文件夹会移到这台 Mac 的废纸篓，可以从废纸篓放回')} checked={view.allowDelete} onChange={(checked) => void remote.setAllowDelete(checked)} />
  </div>
}
