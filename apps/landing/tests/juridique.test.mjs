// Mentions légales et confidentialité, français et anglais (issue #221) : versions anglaises, hreflang, pied,
// adresses tirées de la configuration, et trois passages réservés à l'activation des formulaires.
// node:test, sans dépendance.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { DUREES, pagesJuridiques, PROJET } from '../site/juridique.mjs'
import { renderPage } from '../serve.mjs'
import { FORMULAIRES_ACTIFS } from '../site/activation.mjs'
import { LIENS, TEXTES } from '../site/textes.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const read = (f) => readFileSync(join(ROOT, f), 'utf8')
const FILES = { fr: ['juridique/mentions-legales.html', 'juridique/confidentialite.html'], en: ['en/legal/legal-notice.html', 'en/legal/privacy.html'] }

// Les trois passages « après activation » : repères propres à chacun, dans les deux langues.
const PASSAGES = {
  fr: ['Liste d’attente et formulaires du site — après activation seulement', 'Liste d’attente et formulaires (Brevo), après activation seulement', 'Après activation des formulaires :'],
  en: ['Waitlist and website forms — only once active', 'Waitlist and forms (Brevo), only once active', 'Once the forms are active:']
}

test('le drapeau d’activation des formulaires est un booléen, faux tant que les formulaires ne sont pas en service', () => {
  assert.equal(typeof FORMULAIRES_ACTIFS, 'boolean')
  assert.equal(FORMULAIRES_ACTIFS, false)
})

test('formulaires inactifs : ni ligne du tableau, ni puce Brevo, ni paragraphe ALTCHA, dans les deux langues', () => {
  const pages = pagesJuridiques(false)
  for (const lang of ['fr', 'en']) {
    for (const file of FILES[lang]) {
      const html = pages.get(file)
      assert.ok(html, file)
      for (const p of PASSAGES[lang]) assert.ok(!html.includes(p), `${file} : « ${p} » ne doit pas apparaître`)
      assert.ok(!/Brevo|ALTCHA/.test(html), `${file} : Brevo ou ALTCHA affiché formulaires inactifs`)
    }
  }
})

test('formulaires actifs : les trois passages apparaissent, dans les deux langues', () => {
  const pages = pagesJuridiques(true)
  for (const lang of ['fr', 'en']) {
    const [mentions, privacy] = FILES[lang].map((f) => pages.get(f))
    assert.ok(privacy.includes(PASSAGES[lang][0]), `${lang} : ligne du tableau`)
    assert.ok(privacy.includes(PASSAGES[lang][1]), `${lang} : puce Brevo`)
    assert.ok(privacy.includes(PASSAGES[lang][2]), `${lang} : paragraphe cookies`)
    assert.ok(privacy.includes('498 019 298'), `${lang} : Brevo SAS`)
    assert.ok(!/Brevo|ALTCHA/.test(mentions), `${lang} : les mentions légales ne parlent pas des formulaires`)
  }
})

test('les pages engagées sont celles du drapeau actuel', () => {
  for (const [file, html] of pagesJuridiques()) assert.equal(read(file), html, file)
})

test('les courriels et liens viennent de la configuration, jamais écrits dans les textes', () => {
  const source = read('site/juridique.mjs')
  assert.ok(!/@pulsemyit\.fr|https?:\/\//.test(source), 'adresse écrite en dur dans site/juridique.mjs')
  assert.match(LIENS.donneesPersonnelles, /^donnees\.personnelles@pulsemyit\.fr$/)
  for (const [file, html] of pagesJuridiques(true)) {
    if (/mentions|legal-notice|privacy|confidentialite/.test(file)) assert.ok(html.includes(`mailto:${LIENS.donneesPersonnelles}`), file)
  }
  for (const f of [...FILES.fr, ...FILES.en].slice(0, 1)) assert.ok(read(f).includes(`mailto:${LIENS.courriel}`), f)
  assert.ok(read(FILES.fr[0]).includes(LIENS.scalewayContact.fr))
  assert.ok(read(FILES.en[0]).includes(LIENS.scalewayContact.en))
})

test('les versions anglaises existent, déclarent leur langue et leurs alternatives hreflang en paires', () => {
  for (const [i, enFile] of FILES.en.entries()) {
    const frFile = FILES.fr[i]
    assert.ok(existsSync(join(ROOT, enFile)), enFile)
    const en = read(enFile)
    const fr = read(frFile)
    assert.match(en, /^<!doctype html>\n<html lang="en">/)
    assert.match(fr, /^<!doctype html>\n<html lang="fr">/)
    for (const html of [en, fr]) {
      assert.ok(html.includes(`<link rel="alternate" hreflang="fr" href="{{SITE_URL}}/${frFile}">`), 'hreflang fr')
      assert.ok(html.includes(`<link rel="alternate" hreflang="en" href="{{SITE_URL}}/${enFile}">`), 'hreflang en')
      assert.ok(html.includes(`<link rel="alternate" hreflang="x-default" href="{{SITE_URL}}/${frFile}">`), 'hreflang x-default')
      assert.ok(!/<script\b/i.test(html) && !/style="/.test(html), 'script ou style en ligne')
    }
    assert.ok(en.includes(`<link rel="canonical" href="{{SITE_URL}}/${enFile}">`))
  }
})

test('les pages sont des projets : bandeau et noindex, dans les deux langues, tant que PROJET vaut vrai', () => {
  assert.equal(PROJET, true)
  for (const f of [...FILES.fr, ...FILES.en]) {
    const html = read(f)
    assert.match(html, /<div class="draft" role="note" data-draft>/, f)
    assert.match(html, /<meta name="robots" content="noindex">/, f)
    assert.ok(!/En vigueur au|In force as of/.test(html), `${f} : date d’entrée en vigueur d’un projet`)
  }
  const sitemap = read('sitemap.xml')
  for (const f of [...FILES.fr, ...FILES.en]) assert.ok(!sitemap.includes(`/${f}`), `${f} : un projet n’est pas au sitemap`)
})

test('aucune page publique ne contient de mention interne ni de crochet : Killian, validation, à confirmer, à compléter', () => {
  for (const [file, html] of [...pagesJuridiques(true), ...pagesJuridiques(false)]) {
    assert.ok(!/Killian/.test(html), `${file} : nom d’une personne de l’équipe`)
    assert.ok(!/proposition à valider|proposal pending/i.test(html), `${file} : mention de validation`)
    assert.ok(!/à confirmer|to (be )?confirm|à compléter|to be completed|à recontrôler|to re-check|à vérifier|to check/i.test(html), `${file} : mention à confirmer ou à compléter`)
    assert.ok(!/[\[\]]|class="todo"/.test(html), `${file} : crochet ou repère à compléter`)
  }
  for (const f of [...FILES.fr, ...FILES.en]) assert.ok(!/[\[\]]|class="todo"|Killian/.test(read(f)), `${f} : page engagée`)
})

test('Microsoft : entité, région Europe, transferts États-Unis encadrés par CCT et DPF selon l’avenant, lien public', () => {
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  assert.ok(fr.includes('Microsoft Ireland Operations Limited (Irlande)') && en.includes('Microsoft Ireland Operations Limited (Ireland)'))
  assert.ok(fr.includes('Notre messagerie utilise Microsoft 365 (Microsoft Ireland Operations Limited) ; le compte est rattaché à la région Europe. Microsoft et ses sous-traitants peuvent traiter certaines données aux États-Unis et dans d’autres pays où ils opèrent. Ces transferts sont encadrés par les clauses contractuelles types de la Commission européenne et par la certification de Microsoft au cadre de protection des données UE–États-Unis, prévues dans son avenant sur la protection des données ('))
  assert.ok(en.includes('Our email uses Microsoft 365 (Microsoft Ireland Operations Limited); the account is associated with the Europe region. Microsoft and its sub-processors may process some data in the United States and in other countries where they operate. These transfers are governed by the European Commission’s standard contractual clauses and by Microsoft’s certification under the EU–US Data Privacy Framework, as provided in its data protection addendum ('))
  const dpa = LIENS.microsoftDpa
  assert.equal(dpa, 'https://www.microsoft.com/licensing/docs/view/Microsoft-Products-and-Services-Data-Protection-Addendum-DPA')
  assert.ok(fr.includes(`<a href="${dpa}">Microsoft Products and Services Data Protection Addendum</a>), consultable sur le site de Microsoft.`))
  assert.ok(en.includes(`<a href="${dpa}">Microsoft Products and Services Data Protection Addendum</a>), available on Microsoft’s website.`))
  assert.ok(!/EU Data Boundary/.test(fr + en))
})

test('Scaleway : information sur les pays destinataires et les garanties, aucune clause type promise', () => {
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  assert.ok(fr.includes('Si un transfert hors de l’EEE devenait nécessaire, les personnes concernées seraient informées des pays destinataires et des garanties applicables.'))
  assert.ok(en.includes('If a transfer outside the EEA became necessary, the people concerned would be informed of the destination countries and applicable safeguards.'))
  assert.ok(!/Un tel transfert serait|any such transfer would/.test(fr + en))
})

test('les durées viennent de la constante DUREES : durées légales, aucune durée de compte inactif', () => {
  assert.deepEqual(Object.fromEntries(Object.entries(DUREES).map(([k, v]) => [k, v.fr])), { journauxNavigation: '180 jours', audit: '1 an', sauvegardesBase: '14 jours', demandeCloture: '1 an', suppressionFinContrat: '30 jours', attenteSuppression: 'un mois', archivageContrat: '5 ans', comptabilite: '10 ans', prospection: '3 ans' })
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  assert.ok(fr.includes('Journaux : 180 jours après leur création') && fr.includes('1 an (sécurité et traçabilité), puis effacement automatique') && !/LCEN/.test(fr))
  assert.ok(en.includes('Logs: 180 days') && en.includes('1 year (security and traceability), then automatic deletion') && !/LCEN/.test(en))
  assert.ok(fr.includes('À la fin du contrat, les données sont restituées sur demande puis supprimées dans un délai de 30 jours ; les copies de sauvegarde de la base sont effacées au plus tard 14 jours après, sous réserve des obligations légales.') && fr.includes('conservée 5 ans (prescription, art. 2224 du Code civil et L110-4 du Code de commerce), limitée aux éléments nécessaires à la preuve du contrat, à accès restreint'))
  assert.ok(en.includes('Accounts: for the whole duration of the contract.') && en.includes('deleted within 30 days; the database backup copies are erased at the latest 14 days after that, subject to legal obligations') && en.includes('kept for 5 years') && en.includes('with restricted access'))
  assert.ok(fr.includes('conservées 10 ans (art. L123-22 du Code de commerce), dès que la facturation existera') && en.includes('kept for 10 years (Article L123-22'))
  assert.ok(fr.includes('Demande sans prospection : données supprimées 1 an après la clôture de la demande. Lorsque les données sont utilisées à des fins de prospection : 3 ans après le dernier contact émanant du prospect.'))
  assert.ok(en.includes('Request without marketing: data deleted 1 year after the request is closed. Where the data is used for marketing: 3 years after the prospect’s last contact.'))
  const actif = pagesJuridiques(true)
  assert.ok(actif.get('juridique/confidentialite.html').includes('Jusqu’à l’annonce de la disponibilité de l’offre ou au retrait de la demande, puis suppression dans un délai d’un mois. La prospection distincte (newsletter, contact commercial) : 3 ans après le dernier contact, désinscription possible à tout moment'))
  assert.ok(actif.get('en/legal/privacy.html').includes('Until the offer is announced as available or the request is withdrawn, then deletion within one month. Separate marketing (newsletter, sales contact): 3 years after the last contact; unsubscribe at any time'))
  for (const html of [fr, en, ...actif.values()]) assert.ok(!/au terme de leur cycle|end of their retention cycle|2 ans|2 years|inactif|inactive|1 mois|1 month|journaux d’envoi côté PALMI|PALMI delivery logs/.test(html))
  const source = read('site/juridique.mjs')
  assert.ok(source.indexOf('export const DUREES') < source.indexOf('function mentionsFr'), 'DUREES en tête du fichier')
})

test('directeur de la publication sans « à confirmer », Microsoft dans l’UE, paiement présenté comme prévu', () => {
  const fr = read('juridique/mentions-legales.html')
  const en = read('en/legal/legal-notice.html')
  assert.ok(fr.includes('<p>Directeur de la publication : Xavier BAYLE.</p>') && en.includes('<p>Publication director: Xavier BAYLE.</p>'))
  const frP = read('juridique/confidentialite.html')
  const enP = read('en/legal/privacy.html')
    assert.ok(!/pays d’inscription|sign-up country/.test(frP + enP))
  assert.ok(frP.includes('Lorsque le paiement en ligne sera ouvert, il passera par Stripe (Stripe Payments Europe Limited, Irlande)') && frP.includes('Stancer, établissement de paiement établi en France'))
  assert.ok(frP.includes('Les paiements en ligne ne sont pas encore ouverts. Les modalités de traitement des cartes seront précisées avant leur activation.') && !/ne voit ni ne conserve/.test(frP) && frP.includes('Stripe, Inc.'))
  assert.ok(enP.includes('When online payment opens, it will go through Stripe (Stripe Payments Europe Limited, Ireland)') && enP.includes('Stancer, a payment institution established in France'))
  assert.ok(enP.includes('Online payments are not yet available. Card-processing arrangements will be specified before activation.') && !/neither sees nor keeps/.test(enP) && enP.includes('Stripe, Inc.'))
})

test('la sous-section « La console » des cookies est publiée, sans le widget Feedback Hub', () => {
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  for (const [html, nom] of [[fr, 'fr'], [en, 'en']]) {
    assert.ok(html.includes('__Secure-better-auth.session_token') && html.includes('rmm_locale') && html.includes('rmm-color-mode'), nom)
    assert.ok(html.includes('app.{{SITE_HOST}}'), `${nom} : hôte de la console par jeton`)
    assert.ok(!/Feedback/i.test(html), `${nom} : Feedback Hub ne se publie pas`)
    assert.ok(!/palmi-project\.org/.test(html), `${nom} : adresse écrite en dur`)
  }
  assert.ok(/Feedback Hub : à qualifier avant activation \(consentement\), décision Killian/.test(read('site/juridique.mjs')))
})

test('facturation et transferts : phrases du juriste, sans crochet de transfert', () => {
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  assert.ok(fr.includes('la console ne traite aujourd’hui aucune donnée de facturation ni de paiement'))
  assert.ok(en.includes('the console currently processes no billing or payment data'))
  assert.ok(fr.includes('Aucun transfert hors de l’EEE n’est identifié à ce jour'))
  assert.ok(en.includes('No transfer outside the EEA has been identified to date'))
})

test('le pied et le plan du site anglais mènent aux versions anglaises des deux pages, le reste reste en français', () => {
  const entries = TEXTES.en.juridique
  assert.deepEqual(entries.filter((e) => e[2]).map((e) => e[2]), ['/en/legal/legal-notice.html', '/en/legal/privacy.html'])
  for (const f of ['en/index.html', 'en/pricing/index.html', 'en/sitemap/index.html']) {
    const html = read(f)
    assert.ok(html.includes('<a href="/en/legal/legal-notice.html">Legal notice</a>'), f)
    assert.ok(html.includes('<a href="/en/legal/privacy.html">Privacy</a>'), f)
    assert.ok(html.includes('<a href="/juridique/cgu.html" hreflang="fr">Terms of use</a>'), f)
  }
  assert.ok(read('index.html').includes('href="/juridique/mentions-legales.html"'))
})

test('les textes juridiques n’ajoutent pas de fait : durées, identités et numéros du texte source', () => {
  const fr = read('juridique/mentions-legales.html')
  for (const t of ['979 954 856', 'FR26979954856', '1 000,00 €', '142 050 €', '433 115 904', '03 56 85 01 26', 'Xavier BAYLE']) assert.ok(fr.includes(t), t)
  const en = read('en/legal/legal-notice.html')
  for (const t of ['979 954 856', 'FR26979954856', '€1,000', '€142,050', '433 115 904', '+33 3 56 85 01 26', 'Xavier BAYLE']) assert.ok(en.includes(t), t)
})

test('le jeton {{SITE_HOST}} est remplacé par le nom d’hôte du site servi, dans les deux langues', () => {
  for (const f of ['juridique/confidentialite.html', 'en/legal/privacy.html']) {
    const page = renderPage(read(f), 'https://preprod.example.org')
    assert.ok(page.includes('app.preprod.example.org'), f)
    assert.ok(!page.includes('{{'), `${f} : jeton non remplacé`)
  }
})

test('la phrase sur les durées ne dit pas qu’elles attendent une validation', () => {
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  assert.ok(fr.includes('Les durées indiquées sont celles appliquées ; celles des traitements non encore actifs s’appliqueront dès leur activation.'))
  assert.ok(en.includes('The periods stated are those applied; those for processing not yet active will apply once it is activated.'))
  assert.ok(!/qu’après validation|require approval/.test(fr + en))
})

test('Stripe : transferts possibles, garanties précisées avant l’ouverture, aucune clause type citée', () => {
  const fr = read('juridique/confidentialite.html')
  const en = read('en/legal/privacy.html')
  assert.ok(fr.includes('Des transferts vers les États-Unis (Stripe, Inc.) peuvent intervenir ; leurs garanties seront précisées avant l’ouverture du paiement en ligne.'))
  assert.ok(en.includes('Transfers to the United States (Stripe, Inc.) may occur; their safeguards will be specified before online payment opens.'))
  const stripe = (html) => html.match(/<li><strong>(?:Paiement en ligne|Online payment) \(Stripe\)[\s\S]*?<\/li>/)[0]
  assert.ok(!/clauses contractuelles types|standard contractual clauses/.test(stripe(fr) + stripe(en)), 'Stripe : clauses types')
})
