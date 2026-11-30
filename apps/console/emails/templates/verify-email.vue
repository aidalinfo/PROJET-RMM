<template>
  <!-- Confirmation de l'adresse. Textes FR/EN et liens en jetons [[clef]] (server/lib/mail-templates.ts). -->
  <EmailShell preheader="[[preheader]]" eyebrow="[[eyebrow]]" title="[[title]]" icon="✉️">
    <P>[[greeting]]</P>
    <P>[[intro]]</P>
    <Cta href="[[actionUrl]]" fallback="[[fallback]]">[[action]]</Cta>
    <Note>[[ignore]]</Note>
  </EmailShell>
</template>
