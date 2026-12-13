<template>
  <!-- Invitation dans une organisation. Textes FR/EN et liens en jetons [[clef]] (server/lib/mail-templates.ts). -->
  <EmailShell preheader="[[preheader]]" eyebrow="[[eyebrow]]" title="[[title]]">
    <P>[[intro]]</P>
    <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="100%" style="margin:22px 0 0;">
      <tr>
        <td style="border:1px solid #e2e0f0;border-radius:12px;padding:16px 18px;font-family:Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;">
          <div style="font-size:12px;font-weight:600;letter-spacing:.6px;text-transform:uppercase;color:#574e68;">[[organizationLabel]]</div>
          <div style="margin-top:4px;font-size:17px;font-weight:700;color:#2b0e34;">[[organization]]</div>
          <div style="margin-top:10px;">
            <span style="display:inline-block;padding:4px 10px;border-radius:999px;background:#e4e6fc;font-size:12px;font-weight:600;color:#3b4fe0;">[[role]]</span>
          </div>
        </td>
      </tr>
    </table>
    <Cta href="[[actionUrl]]" fallback="[[fallback]]">[[action]]</Cta>
    <Note>[[validity]]</Note>
  </EmailShell>
</template>
