// Les pages FR portent les espaces de la typographie française (#245, site/typographie.mjs) : les assertions
// de contenu comparent avec les espaces ordinaires d'origine. tests/typographie.test.mjs vérifie le brut.
export const ordinaire = (s) => s.replace(/\u00a0:/g, ' :').replace(/\u202f/g, ' ')
