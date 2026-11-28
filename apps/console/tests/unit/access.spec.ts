// CDC S10 et lot 1 critère 2 : droits de chaque rôle d'organisation, vérifiés pour CHAQUE couple
// (rôle, action). La table attendue est écrite à la main : toute modification de shared/access.ts
// doit la mettre à jour explicitement.
import { describe, expect, it } from 'vitest'

import { assignableRoles, can, hasRole, isInstanceAdmin, ORG_ROLES, statements, type OrgRole, type Resource } from '../../shared/access'

const EXPECTED: Record<OrgRole, string[]> = {
  owner: ['organization:update', 'organization:delete', 'member:create', 'member:update', 'member:delete', 'invitation:create', 'invitation:cancel', 'billing:manage'],
  admin: ['organization:update', 'member:create', 'member:update', 'member:delete', 'invitation:create', 'invitation:cancel'],
  technician: [],
  viewer: [],
}

const couples = (Object.keys(statements) as Resource[]).flatMap((resource) => statements[resource].map((action) => [resource, action] as const))

describe("matrice des droits d'organisation", () => {
  it('couvre toutes les ressources déclarées', () => {
    expect(couples.length).toBe(15)
  })

  for (const role of ORG_ROLES) {
    for (const [resource, action] of couples) {
      const expected = EXPECTED[role].includes(`${resource}:${action}`)
      it(`${role} ${expected ? 'peut' : 'ne peut pas'} ${resource}:${action}`, () => {
        expect(can(role, resource, action as never)).toBe(expected)
      })
    }
  }

  it('un technicien ne modifie pas les droits (S10)', () => {
    expect(can('technician', 'member', 'update')).toBe(false)
    expect(can('technician', 'member', 'create')).toBe(false)
    expect(can('technician', 'member', 'delete')).toBe(false)
    expect(can('technician', 'invitation', 'create')).toBe(false)
    expect(assignableRoles('technician')).toEqual([])
  })

  it('facturation : le seul propriétaire (capacité manage_billing de crates/server-core/src/authz.rs)', () => {
    expect(ORG_ROLES.filter((r) => can(r, 'billing', 'manage'))).toEqual(['owner'])
  })

  it('rôle inconnu ou absent : aucun droit', () => {
    expect(can('superuser', 'member', 'update')).toBe(false)
    expect(can(null, 'member', 'update')).toBe(false)
    expect(can('', 'organization', 'delete')).toBe(false)
  })

  it('liste de rôles (format Better Auth « a,b ») : union des droits', () => {
    expect(can('viewer,admin', 'member', 'update')).toBe(true)
  })

  it('seul un propriétaire peut attribuer le rôle de propriétaire', () => {
    expect(assignableRoles('owner')).toEqual(['owner', 'admin', 'technician', 'viewer'])
    expect(assignableRoles('admin')).toEqual(['admin', 'technician', 'viewer'])
    expect(assignableRoles('viewer')).toEqual([])
  })
})

describe('rôles multiples (format Better Auth « a,b »)', () => {
  it('hasRole : rôle exact parmi la liste, espaces tolérés, pas de correspondance partielle', () => {
    expect(hasRole('admin', 'admin')).toBe(true)
    expect(hasRole('user,admin', 'admin')).toBe(true)
    expect(hasRole('user, admin', 'admin')).toBe(true)
    expect(hasRole('user,superadmin', 'admin')).toBe(false)
    expect(hasRole('administrator', 'admin')).toBe(false)
    expect(hasRole('', 'admin')).toBe(false)
    expect(hasRole(null, 'admin')).toBe(false)
    expect(hasRole(undefined, 'owner')).toBe(false)
  })

  it("isInstanceAdmin : rôle global « admin » seul ou parmi d'autres", () => {
    expect(isInstanceAdmin({ role: 'admin' })).toBe(true)
    expect(isInstanceAdmin({ role: 'user,admin' })).toBe(true)
    expect(isInstanceAdmin({ role: 'user' })).toBe(false)
    expect(isInstanceAdmin({ role: null })).toBe(false)
    expect(isInstanceAdmin(null)).toBe(false)
  })

  it('assignableRoles : un propriétaire parmi plusieurs rôles nomme un propriétaire', () => {
    expect(assignableRoles('admin,owner')).toContain('owner')
    expect(assignableRoles('admin')).not.toContain('owner')
  })
})
