// Réglages des composants Nuxt UI. Icônes par défaut des composants Nuxt UI (chevrons des sélecteurs, croix des modales, coches,
// pagination, chargement…). Nuxt UI 4 les prend par défaut dans la collection `lucide`, qui n'est pas
// installée : la console ne sert que `@iconify-json/material-symbols` (nuxt.config.ts, `icon`), sans
// repli sur l'API Iconify. Chaque clé de `defaultIcons` de @nuxt/ui est donc surchargée par son
// équivalent Material Symbols, style « rounded » comme RmmIcon. Le test
// tests/unit/ui-icons.spec.ts vérifie que toutes les clés de la version installée de @nuxt/ui sont
// couvertes et que chaque icône existe dans la collection.
export default defineAppConfig({
  ui: {
    // Interrupteur (#157, brandbook PALMI v0.2.1) : piste éteinte en `--control-off` (3:1 au moins sur la
    // surface, WCAG 1.4.11), bordure appuyée de 1,5 px ; l'état se lit à la position du curseur, sans libellé
    // « Activé / Désactivé » (décision de relecture design, #166). `role="switch"` et `aria-checked` viennent
    // de Reka UI. tests/unit/switch-style.spec.ts vérifie ces classes, tests/unit/theme-contrast.spec.ts les contrastes.
    switch: {
      slots: {
        base: 'border-[1.5px] data-[state=unchecked]:bg-(--control-off) data-[state=unchecked]:border-(--control-off) data-[state=checked]:border-(--accent)',
      },
    },
    icons: {
      arrowDown: 'i-material-symbols-arrow-downward-rounded',
      arrowLeft: 'i-material-symbols-arrow-back-rounded',
      arrowRight: 'i-material-symbols-arrow-forward-rounded',
      arrowUp: 'i-material-symbols-arrow-upward-rounded',
      caution: 'i-material-symbols-error-outline-rounded',
      check: 'i-material-symbols-check-rounded',
      chevronDoubleLeft: 'i-material-symbols-keyboard-double-arrow-left-rounded',
      chevronDoubleRight: 'i-material-symbols-keyboard-double-arrow-right-rounded',
      chevronDown: 'i-material-symbols-keyboard-arrow-down-rounded',
      chevronLeft: 'i-material-symbols-chevron-left-rounded',
      chevronRight: 'i-material-symbols-chevron-right-rounded',
      chevronUp: 'i-material-symbols-keyboard-arrow-up-rounded',
      close: 'i-material-symbols-close-rounded',
      copy: 'i-material-symbols-content-copy-outline-rounded',
      copyCheck: 'i-material-symbols-library-add-check-outline-rounded',
      dark: 'i-material-symbols-dark-mode-outline-rounded',
      drag: 'i-material-symbols-drag-indicator',
      edit: 'i-material-symbols-edit-outline-rounded',
      ellipsis: 'i-material-symbols-more-horiz',
      error: 'i-material-symbols-cancel-outline-rounded',
      external: 'i-material-symbols-arrow-outward-rounded',
      eye: 'i-material-symbols-visibility-outline-rounded',
      eyeOff: 'i-material-symbols-visibility-off-outline-rounded',
      file: 'i-material-symbols-draft-outline-rounded',
      folder: 'i-material-symbols-folder-outline-rounded',
      folderOpen: 'i-material-symbols-folder-open-outline-rounded',
      hash: 'i-material-symbols-tag-rounded',
      info: 'i-material-symbols-info-outline-rounded',
      light: 'i-material-symbols-light-mode-outline-rounded',
      loading: 'i-material-symbols-progress-activity',
      menu: 'i-material-symbols-menu-rounded',
      minus: 'i-material-symbols-remove-rounded',
      panelClose: 'i-material-symbols-left-panel-close-outline-rounded',
      panelOpen: 'i-material-symbols-left-panel-open-outline-rounded',
      plus: 'i-material-symbols-add-rounded',
      reload: 'i-material-symbols-refresh-rounded',
      search: 'i-material-symbols-search-rounded',
      stop: 'i-material-symbols-stop-outline-rounded',
      star: 'i-material-symbols-star-outline-rounded',
      success: 'i-material-symbols-check-circle-outline-rounded',
      system: 'i-material-symbols-computer-outline-rounded',
      tip: 'i-material-symbols-lightbulb-outline-rounded',
      trash: 'i-material-symbols-delete-outline-rounded',
      upload: 'i-material-symbols-upload-rounded',
      warning: 'i-material-symbols-warning-outline-rounded',
    },
  },
})
