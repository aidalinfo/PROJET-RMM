// Caddy de l'installation compose (deploy/compose/caddy/Dockerfile) : Caddy standard plus le module
// layer4 (github.com/mholt/caddy-l4). Remplace `xcaddy build` (issue #40) : versions de Caddy, de
// caddy-l4 et de TOUTES leurs dépendances figées par go.mod et go.sum, versionnés et vérifiés à la
// construction (`-mod=readonly`, base de sommes de contrôle de Go).
package main

import (
	caddycmd "github.com/caddyserver/caddy/v2/cmd"

	_ "github.com/caddyserver/caddy/v2/modules/standard"
	_ "github.com/mholt/caddy-l4"
)

func main() {
	caddycmd.Main()
}
