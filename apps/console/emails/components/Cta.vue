<script setup lang="ts">
// Bouton « bulletproof » (table + bgcolor) suivi du lien en clair, pour un client qui n'affiche pas le
// bouton. `fallback` : la phrase qui introduit le lien. Blanc sur #3b4fe0 : 5,0:1.
defineProps<{ href: string; fallback: string }>()
const FONT = "Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif"
</script>

<template>
  <table role="presentation" cellpadding="0" cellspacing="0" border="0" style="margin:28px 0 0;">
    <tr>
      <td align="center" bgcolor="#3b4fe0" style="border-radius:10px;">
        <a :href="href" target="_blank" :style="`display:inline-block;padding:13px 24px;font-family:${FONT};font-size:15px;font-weight:600;line-height:1;color:#ffffff;text-decoration:none;border-radius:10px;`"><slot /></a>
      </td>
    </tr>
  </table>
  <p :style="`margin:22px 0 0;font-family:${FONT};font-size:12px;line-height:1.5;color:#574e68;`">{{ fallback }}</p>
  <p :style="`margin:4px 0 0;font-family:'SFMono-Regular',Menlo,Consolas,monospace;font-size:12px;line-height:1.5;word-break:break-all;`">
    <a :href="href" target="_blank" style="color:#3b4fe0;text-decoration:none;">{{ href }}</a>
  </p>
</template>
