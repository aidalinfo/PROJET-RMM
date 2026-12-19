<script setup lang="ts">
const host = import.meta.client ? window.location.host : ''
const version = useRuntimeConfig().public.appVersion
</script>

<template>
  <div class="min-h-screen grid grid-cols-1 min-[840px]:grid-cols-2 bg-(--bg) text-(--text)">
    <main class="min-w-0 min-h-svh flex flex-col justify-between gap-10 px-6 py-8 min-[840px]:col-start-2 min-[840px]:row-start-1 min-[840px]:gap-12 min-[840px]:px-14 min-[840px]:py-10">
      <div class="min-[840px]:invisible"><AppLogo /></div>
      <div class="w-full max-w-[380px] self-center flex flex-col gap-7"><slot /></div>
      <div class="flex flex-col gap-2" data-test="auth-footer">
        <LegalLinks />
        <SourceCodeLink target="server" />
        <div class="flex justify-between gap-4 text-small text-(--text-3)">
          <span class="min-w-0 truncate">{{ host }}</span>
          <span class="flex-none">{{ $t('app.version', { version }) }}</span>
        </div>
      </div>
    </main>
    <div class="hidden min-[840px]:flex relative overflow-hidden min-h-[460px] flex-col justify-between gap-4 px-14 pt-11 pb-14 bg-(--side-bg) text-(--side-text) min-[840px]:col-start-1 min-[840px]:row-start-1" data-test="auth-panel">
      <div aria-hidden="true"><AppLogo inverted /></div>
      <div aria-hidden="true" class="auth-symbol absolute -right-20 -bottom-40 w-[400px] h-[476px] bg-(--side-active) pointer-events-none" />
      <div class="relative flex flex-col gap-4 pointer-events-none">
        <p class="m-0 font-semibold tracking-[-0.025em] text-display max-w-[520px] text-balance">{{ $t('auth.hero.signature') }}</p>
        <p aria-hidden="true" class="m-0 text-(--side-text-2) max-w-[440px] text-lead">{{ $t('auth.hero.subtitle') }}</p>
      </div>
      <span aria-hidden="true" class="relative font-mono text-small text-(--side-text-2)">{{ host }}</span>
    </div>
  </div>
</template>

<style scoped>
.auth-symbol {
  mask: url('/brand/PALMI_symbole_aubergine.svg') center / contain no-repeat;
}
</style>
