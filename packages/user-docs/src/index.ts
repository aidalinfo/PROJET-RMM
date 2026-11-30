// Aide de la console (ADR 0016) : pages en Markdown restreint par langue (`content/`), lecteur sans
// dépendance et catalogue. Les fichiers `.md` sont chargés par la console (`import.meta.glob`).
export * from './catalog'
export * from './markdown'
