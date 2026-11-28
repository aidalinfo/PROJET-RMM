// Modèle d'accès des organisations (plugin `organization` de Better Auth), partagé entre le serveur
// (vérification) et la console (affichage des actions permises). Source unique : un changement ici
// change à la fois ce que le serveur accepte et ce que l'interface propose.
//
// Rôles du CDC (§11, S10) : `owner`, `admin`, `technician`, `viewer`. Le technicien ne modifie
// jamais les droits : ni invitation, ni changement de rôle, ni retrait de membre.
//
// `billing:manage` est la capacité `manage_billing` des services Rust (`crates/server-core/src/authz.rs`) :
// le seul propriétaire gère l'abonnement de son organisation (CDC §11.3, lot 12).

import { createAccessControl } from 'better-auth/plugins/access'

/** Ressources et actions gérées par Better Auth au niveau de l'organisation. */
export const statements = {
  organization: ['update', 'delete'],
  member: ['create', 'update', 'delete'],
  invitation: ['create', 'cancel'],
  team: ['create', 'update', 'delete'],
  ac: ['create', 'read', 'update', 'delete'],
  billing: ['manage'],
} as const

export const ac = createAccessControl(statements)

export const owner = ac.newRole({
  organization: ['update', 'delete'],
  member: ['create', 'update', 'delete'],
  invitation: ['create', 'cancel'],
  team: [],
  ac: [],
  billing: ['manage'],
})

export const admin = ac.newRole({
  organization: ['update'],
  member: ['create', 'update', 'delete'],
  invitation: ['create', 'cancel'],
  team: [],
  ac: [],
  billing: [],
})

export const technician = ac.newRole({
  organization: [],
  member: [],
  invitation: [],
  team: [],
  ac: [],
  billing: [],
})

export const viewer = ac.newRole({
  organization: [],
  member: [],
  invitation: [],
  team: [],
  ac: [],
  billing: [],
})

export const roles = { owner, admin, technician, viewer }

export type OrgRole = keyof typeof roles
export const ORG_ROLES = ['owner', 'admin', 'technician', 'viewer'] as const satisfies readonly OrgRole[]

/** Rôle attribué au créateur d'une organisation. */
export const CREATOR_ROLE: OrgRole = 'owner'

export type Resource = keyof typeof statements
export type Action<R extends Resource> = (typeof statements)[R][number]

export function isOrgRole(value: unknown): value is OrgRole {
  return typeof value === 'string' && (ORG_ROLES as readonly string[]).includes(value)
}

/**
 * Le rôle `wanted` figure-t-il dans `role` ? Better Auth stocke plusieurs rôles séparés par des virgules
 * (« user,admin ») : le plugin `admin` les accepte, une comparaison stricte (`role === 'admin'`) en
 * refuserait un. Sert au rôle global (plugin `admin`) comme au rôle dans une organisation.
 */
export function hasRole(role: string | null | undefined, wanted: string): boolean {
  if (!role) return false
  return role.split(',').some((r) => r.trim() === wanted)
}

/** Administrateur de l'instance : rôle global `admin` du plugin `admin`, seul ou parmi d'autres. */
export function isInstanceAdmin(user: { role?: string | null } | null | undefined): boolean {
  return hasRole(user?.role, 'admin')
}

/**
 * Le rôle (ou la liste de rôles séparés par des virgules, format de Better Auth) permet-il l'action ?
 * Un rôle inconnu ne donne aucun droit.
 */
export function can<R extends Resource>(role: string | null | undefined, resource: R, action: Action<R>): boolean {
  if (!role) return false
  return role.split(',').some((name) => {
    const trimmed = name.trim()
    if (!isOrgRole(trimmed)) return false
    const request = { [resource]: [action] } as Parameters<(typeof roles)[OrgRole]['authorize']>[0]
    return roles[trimmed].authorize(request).success
  })
}

/** Rôles qu'un membre peut attribuer : seul un propriétaire peut nommer un propriétaire. */
export function assignableRoles(actorRole: string | null | undefined): OrgRole[] {
  if (!can(actorRole, 'member', 'update') && !can(actorRole, 'invitation', 'create')) return []
  const isOwner = hasRole(actorRole, 'owner')
  return ORG_ROLES.filter((r) => r !== 'owner' || isOwner)
}
