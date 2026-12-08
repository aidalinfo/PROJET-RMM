<script setup lang="ts">
// Document des courriels, à la place du `<Layout>` de Maizzle : celui-ci charge Inter depuis Google
// Fonts (fonts.googleapis.com, fonts.gstatic.com), ce qui signale l'ouverture du courriel à un tiers.
// Décision du brandbook (#138) : police système, Inter seulement si elle est installée sur le poste.
// Aucune ressource distante dans l'en-tête ; la seule image est le signe servi par la console.
// Outlook bureau ne retombe pas sur la police suivante de la pile quand la première manque (il prend
// Times New Roman) : le bloc conditionnel `mso` lui impose Arial.
// La langue (`lang`) est posée au remplissage : jeton [[lang]] (emails/build.ts, mail-templates.ts).
import { createStaticVNode } from 'vue'

const FONT = "Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif"

// Commentaires conditionnels : le compilateur Vue retire les commentaires du gabarit, d'où des nœuds
// statiques (même procédé que le `<Layout>` de Maizzle).
const MsoHead = () => createStaticVNode(
  `<!--[if mso]>
    <style>
      td,th,div,p,a,span,h1,h2,h3,h4,h5,h6 {font-family: Arial, sans-serif !important; mso-line-height-rule: exactly;}
    </style>
  <![endif]-->`,
  1,
)

const msoBody = `<!--[if mso]>
  <xml>
    <o:OfficeDocumentSettings>
      <o:PixelsPerInch>96</o:PixelsPerInch>
    </o:OfficeDocumentSettings>
    <w:WordDocument>
      <w:DontUseAdvancedTypographyReadingMail />
    </w:WordDocument>
  </xml>
<![endif]-->`
</script>

<template>
  <html lang="en" dir="ltr" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office">
  <head>
    <meta charset="utf-8">
    <meta name="x-apple-disable-message-reformatting">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="format-detection" content="telephone=no, date=no, address=no, email=no, url=no">
    <meta name="color-scheme" content="light dark">
    <meta name="supported-color-schemes" content="light dark">
    <MsoHead />
  </head>
  <body style="margin:0;width:100%;height:100%;padding:0;word-break:break-word;">
    <span style="display:none" v-html="msoBody"></span>
    <div role="article" aria-roledescription="email" lang="[[lang]]" dir="ltr" :style="`font-size:16px;font-family:${FONT};`">
      <slot />
    </div>
  </body>
  </html>
</template>
