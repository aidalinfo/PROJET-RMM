// Pages de l'aide, dans l'ordre de l'index (ADR 0016). Chaque page existe dans chaque langue :
// `content/<langue>/<page>.md` (tests/content.spec.ts). Le titre et le sommaire viennent du fichier.

export const USER_DOC_LOCALES = ['fr', 'en'] as const
export type UserDocLocale = (typeof USER_DOC_LOCALES)[number]

export const USER_DOC_PAGES = ['getting-started', 'windows', 'linux', 'macos', 'android', 'update-uninstall', 'troubleshooting', 'ai-actions', 'terminal-sessions'] as const
export type UserDocSlug = (typeof USER_DOC_PAGES)[number]

export const isUserDocSlug = (value: string): value is UserDocSlug => (USER_DOC_PAGES as readonly string[]).includes(value)

/** Guide d'installation de chaque système (lien depuis « Ajouter un appareil »). */
export const INSTALL_GUIDES: Record<'windows' | 'linux' | 'macos' | 'android', UserDocSlug> = {
  windows: 'windows',
  linux: 'linux',
  macos: 'macos',
  android: 'android',
}

export type UserDocGroup = 'start' | 'install' | 'manage'
export const USER_DOC_GROUPS: readonly UserDocGroup[] = ['start', 'install', 'manage']

/**
 * Présentation de chaque page dans l'aide : rubrique, icône Material Symbols, mise en page (`steps` :
 * sections en étapes ; `faq` : sections repliables) et étiquettes des cartes de l'accueil (formats
 * de fichier, identiques dans toutes les langues).
 */
export const USER_DOC_META: Record<UserDocSlug, { group: UserDocGroup; icon: string; layout: 'steps' | 'faq'; tags?: readonly string[] }> = {
  'getting-started': { group: 'start', icon: 'checklist', layout: 'steps' },
  windows: { group: 'install', icon: 'desktop-windows', layout: 'steps', tags: ['.exe', 'PowerShell'] },
  linux: { group: 'install', icon: 'terminal', layout: 'steps', tags: ['.deb', '.rpm'] },
  macos: { group: 'install', icon: 'laptop-mac', layout: 'steps', tags: ['Terminal'] },
  android: { group: 'install', icon: 'mobile-2', layout: 'steps', tags: ['.apk'] },
  'update-uninstall': { group: 'manage', icon: 'sync', layout: 'steps' },
  troubleshooting: { group: 'manage', icon: 'build', layout: 'faq' },
  'ai-actions': { group: 'manage', icon: 'hub', layout: 'steps' },
  'terminal-sessions': { group: 'manage', icon: 'terminal', layout: 'steps' },
}
