<script setup lang="ts">
// Coque PALMI commune aux courriels ; tableaux et couleurs explicites pour les clients mail.
defineProps<{ preheader: string; eyebrow: string; title: string }>()
const FONT = "Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif"
</script>

<template>
  <MailLayout>
    <Preheader>{{ preheader }}</Preheader>

    <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="100%" bgcolor="#f8f7fd" style="background:#f8f7fd;">
      <tr>
        <td align="center" style="padding:36px 16px 40px;">
          <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="100%" style="width:100%;max-width:560px;">
            <tr>
              <td style="padding:0 4px 18px;">
                <img src="[[brandMarkUrl]]" width="72" alt="PALMI" style="display:block;width:72px;height:auto;border:0;">
              </td>
            </tr>
            <tr>
              <td bgcolor="#ffffff" style="background:#ffffff;border:1px solid #e2e0f0;border-radius:16px;overflow:hidden;">
                <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="100%">
                  <tr>
                    <td height="4" bgcolor="#3b4fe0" style="height:4px;font-size:0;line-height:0;background:#3b4fe0;">&nbsp;</td>
                  </tr>
                  <tr>
                    <td style="padding:34px 40px 36px;">
                      <div :style="`font-family:${FONT};font-size:12px;font-weight:700;letter-spacing:1.3px;text-transform:uppercase;color:#3b4fe0;`">{{ eyebrow }}</div>
                      <h1 :style="`margin:8px 0 0;font-family:${FONT};font-size:25px;font-weight:700;letter-spacing:-.6px;line-height:1.2;color:#2b0e34;`">{{ title }}</h1>
                      <slot />
                    </td>
                  </tr>
                </table>
              </td>
            </tr>
            <tr>
              <td align="center" :style="`padding:22px 24px 0;font-family:${FONT};font-size:12px;line-height:1.6;color:#685f78;`">
                [[footer]]<br>
                <a href="[[consoleUrl]]" target="_blank" style="color:#574e68;font-weight:600;text-decoration:none;">[[consoleHost]]</a>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </MailLayout>
</template>
