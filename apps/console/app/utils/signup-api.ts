// Erreur d'une route de l'inscription libre (ADR 0035), rendue par `$fetch` : code, champ refusé et statut.
export interface SignupApiError {
  code?: string
  field?: string
  status?: number
}

export function signupApiError(error: unknown): SignupApiError {
  const { statusCode, data } = (error ?? {}) as { statusCode?: number; data?: { data?: { code?: unknown; field?: unknown } } }
  const { code, field } = data?.data ?? {}
  return {
    status: statusCode,
    ...(typeof code === 'string' ? { code } : {}),
    ...(typeof field === 'string' ? { field } : {}),
  }
}
