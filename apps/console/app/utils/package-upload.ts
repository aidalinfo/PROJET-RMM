// Dépôt du fichier d'une version MSI ou EXE (`PUT /package-versions/{id}/file`) : le corps part **en
// flux brut** (`application/octet-stream`), pas en JSON ni en formulaire. `fetch` ne rapporte pas la
// progression d'un envoi : on passe par XMLHttpRequest, qui expose `upload.onprogress`. La taille et
// l'empreinte SHA-256 sont celles que le serveur calcule et renvoie ; la console n'en calcule aucune.
import type { Schemas } from '@rmm/api-client'
import type { InjectionKey } from 'vue'

export interface UploadProgress {
  loaded: number
  total: number
}

export type UploadResult =
  | { ok: true; version: Schemas['PackageVersionDto'] }
  /** `status` 0 : connexion coupée (un 413 peut aussi se manifester ainsi si le serveur ferme le flux). */
  | { ok: false; status: number; code?: string }

export type PackageUploader = (versionId: string, file: File, onProgress: (progress: UploadProgress) => void) => Promise<UploadResult>

export const PACKAGE_UPLOADER_KEY: InjectionKey<PackageUploader> = Symbol('rmm-package-uploader')

/** Ce dont l'envoi a besoin d'un XMLHttpRequest (doublure possible dans les tests). */
export interface UploadXhr {
  status: number
  responseText: string
  upload: { onprogress: ((event: { loaded: number; total: number; lengthComputable: boolean }) => void) | null }
  onload: (() => void) | null
  onerror: (() => void) | null
  onabort: (() => void) | null
  open(method: string, url: string): void
  setRequestHeader(name: string, value: string): void
  send(body: Blob): void
}

export interface PackageUploaderOptions {
  /** Base `…/api/v1`. */
  baseUrl: string
  getToken: () => string | Promise<string>
  onUnauthorized?: () => void
  createXhr?: () => UploadXhr
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text)
  } catch {
    return null
  }
}

export function createPackageUploader(options: PackageUploaderOptions): PackageUploader {
  const createXhr = options.createXhr ?? (() => new XMLHttpRequest() as unknown as UploadXhr)
  return async (versionId, file, onProgress) => {
    const token = await options.getToken()
    const url = `${options.baseUrl.replace(/\/+$/, '')}/package-versions/${encodeURIComponent(versionId)}/file?file_name=${encodeURIComponent(file.name)}`
    return new Promise<UploadResult>((resolve) => {
      const xhr = createXhr()
      xhr.upload.onprogress = (event) => {
        onProgress({ loaded: event.loaded, total: event.lengthComputable ? event.total : file.size })
      }
      xhr.onload = () => {
        const body = parseJson(xhr.responseText) as { code?: unknown } | null
        if (xhr.status === 200 && body && typeof body === 'object' && 'id' in body) {
          onProgress({ loaded: file.size, total: file.size })
          resolve({ ok: true, version: body as unknown as Schemas['PackageVersionDto'] })
          return
        }
        if (xhr.status === 401) options.onUnauthorized?.()
        resolve({ ok: false, status: xhr.status, code: typeof body?.code === 'string' ? body.code : undefined })
      }
      xhr.onerror = () => resolve({ ok: false, status: 0 })
      xhr.onabort = () => resolve({ ok: false, status: 0 })
      xhr.open('PUT', url)
      xhr.setRequestHeader('Authorization', `Bearer ${token}`)
      xhr.setRequestHeader('Content-Type', 'application/octet-stream')
      xhr.send(file)
    })
  }
}
