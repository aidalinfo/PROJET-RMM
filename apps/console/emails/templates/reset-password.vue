<template>
  <!-- Réinitialisation du mot de passe. Textes FR/EN et liens en jetons [[clef]] (server/lib/mail-templates.ts). -->
  <EmailShell preheader="[[preheader]]" eyebrow="[[eyebrow]]" title="[[title]]">
    <P>[[greeting]]</P>
    <P>[[intro]]</P>
    <Cta href="[[actionUrl]]" fallback="[[fallback]]">[[action]]</Cta>
    <Note><strong style="color:#2b0e34;">[[validity]]</strong> [[ignore]]</Note>
  </EmailShell>
</template>
