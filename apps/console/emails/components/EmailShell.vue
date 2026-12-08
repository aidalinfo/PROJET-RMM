<script setup lang="ts">
// Coque des courriels de la console : direction « graphite » de la maquette (fond gris bleuté, carte
// blanche, accent #156cdd de la marque). Tables et couleurs littérales pour Gmail, Outlook et Apple Mail.
// En-tête : le signe de la console (carré accent, icône « hub », AppLogo.vue), PNG servi par la console à son
// URL de base (jeton brandMarkUrl, server/lib/email/brand-mark.ts), texte alternatif « RMM » en blanc ; images
// bloquées, le carré bleu et le nom restent. Bandeau du haut : aplat #156cdd, sans dégradé.
// Jetons communs, remplis par server/lib/mail-templates.ts : appName, brandMarkUrl, consoleUrl,
// consoleHost, footer.
// Pied : #5c6170 sur #eef0f4 (5,4:1), lien #3d4250 (8,8:1).
defineProps<{ preheader: string; eyebrow: string; title: string; icon: string }>()
const FONT = "Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif"
</script>

<template>
  <MailLayout>
    <Preheader>{{ preheader }}</Preheader>

    <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="100%" bgcolor="#eef0f4" style="background:#eef0f4;">
      <tr>
        <td align="center" style="padding:36px 16px 40px;">
          <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="560" style="width:560px;max-width:560px;">
            <tr>
              <td style="padding:0 4px 18px;">
                <table role="presentation" cellpadding="0" cellspacing="0" border="0">
                  <tr>
                    <td width="32" height="32" align="center" valign="middle" bgcolor="#156cdd" style="width:32px;height:32px;border-radius:8px;line-height:20px;"><img src="[[brandMarkUrl]]" width="20" height="20" alt="[[appName]]" :style="`display:block;width:20px;height:20px;border:0;font-family:${FONT};font-size:9px;font-weight:700;line-height:20px;color:#ffffff;`"></td>
                    <td :style="`padding-left:10px;font-family:${FONT};font-size:16px;font-weight:700;letter-spacing:-.2px;color:#1f2430;`">[[appName]]</td>
                  </tr>
                </table>
              </td>
            </tr>
            <tr>
              <td bgcolor="#ffffff" style="background:#ffffff;border:1px solid #e1e4ea;border-radius:16px;overflow:hidden;">
                <table role="presentation" cellpadding="0" cellspacing="0" border="0" width="100%">
                  <tr>
                    <td height="4" bgcolor="#156cdd" style="height:4px;font-size:0;line-height:0;background:#156cdd;">&nbsp;</td>
                  </tr>
                  <tr>
                    <td style="padding:34px 40px 36px;">
                      <table role="presentation" cellpadding="0" cellspacing="0" border="0">
                        <tr>
                          <td width="48" height="48" align="center" valign="middle" bgcolor="#e8f0fc" style="width:48px;height:48px;border-radius:12px;font-size:24px;line-height:48px;">{{ icon }}</td>
                        </tr>
                      </table>
                      <div :style="`margin-top:22px;font-family:${FONT};font-size:11.5px;font-weight:700;letter-spacing:1.3px;text-transform:uppercase;color:#156cdd;`">{{ eyebrow }}</div>
                      <h1 :style="`margin:8px 0 0;font-family:${FONT};font-size:25px;font-weight:700;letter-spacing:-.6px;line-height:1.2;color:#1f2430;`">{{ title }}</h1>
                      <slot />
                    </td>
                  </tr>
                </table>
              </td>
            </tr>
            <tr>
              <td align="center" :style="`padding:22px 24px 0;font-family:${FONT};font-size:12px;line-height:1.6;color:#5c6170;`">
                [[footer]]<br>
                <a href="[[consoleUrl]]" target="_blank" style="color:#3d4250;font-weight:600;text-decoration:none;">[[consoleHost]]</a>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </MailLayout>
</template>
