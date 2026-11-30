// Pages de l'aide, dans l'ordre de l'index (ADR 0016). Chaque page existe dans chaque langue :
// `content/<langue>/<page>.md` (tests/content.spec.ts). Le titre et le sommaire viennent du fichier.

export const USER_DOC_LOCALES = ['fr', 'en'] as const
export type UserDocLocale = (typeof USER_DOC_LOCALES)[number]

export const USER_DOC_PAGES = ['getting-started', 'windows', 'linux', 'macos', 'update-uninstall', 'troubleshooting'] as const
export type UserDocSlug = (typeof USER_DOC_PAGES)[number]

export const isUserDocSlug = (value: string): value is UserDocSlug => (USER_DOC_PAGES as readonly string[]).includes(value)

/** Guide d'installation de chaque système (lien depuis « Ajouter un appareil »). */
export const INSTALL_GUIDES: Record<'windows' | 'linux' | 'macos', UserDocSlug> = {
  windows: 'windows',
  linux: 'linux',
  macos: 'macos',
}
