<template>
  <!-- Action d'un administrateur de l'organisation sur le compte (issue #315) : accès désactivé ou réactivé,
       2FA exigée ou réinitialisée, mot de passe à changer. Textes FR/EN en jetons [[clef]] (server/lib/mail-templates.ts). -->
  <EmailShell preheader="[[preheader]]" eyebrow="[[eyebrow]]" title="[[title]]">
    <P>[[greeting]]</P>
    <P>[[intro]]</P>
    <P>[[next]]</P>
    <Cta href="[[actionUrl]]" fallback="[[fallback]]">[[action]]</Cta>
    <Note>[[unexpected]]</Note>
  </EmailShell>
</template>
