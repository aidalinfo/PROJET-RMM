// Envoi du fichier d'une version de paquet (utils/package-upload.ts), fourni par le greffon
// `plugins/rmm-client.ts`. `null` hors de l'application (l'écran affiche alors une erreur d'envoi).
import { inject } from 'vue'

import { PACKAGE_UPLOADER_KEY, type PackageUploader } from '~/utils/package-upload'

export function usePackageUploader(): PackageUploader | null {
  return inject(PACKAGE_UPLOADER_KEY, null)
}
