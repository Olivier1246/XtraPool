# Proxy HTTPS : nginx ou autre chose ? (angle sécurité)

Vérification faite le 08/12/2026, à la demande d'Olivier. Sources en bas de page.

## Réponse courte

- Aucun logiciel tout prêt n'est meilleur que nginx sur les trois critères à la fois : sûreté du langage, protections dont nous avons besoin, correctifs fournis par Ubuntu.
- **Caddy** est l'alternative sérieuse : écrit en Go, il échappe à la famille de failles qui domine chez nginx en 2026. Il lui manque en revanche deux protections que notre configuration utilise, et ses correctifs ne passent pas par le canal standard d'Ubuntu.
- **nginx est conservé pour l'instant**, avec une surface réduite et une configuration testée. L'essai de Caddy en laboratoire n'a pas pu être fait (voir « Ce qui n'a pas pu être fait »).

## Ce dont nous avons besoin

| Besoin | Pourquoi |
| --- | --- |
| HTTPS, fichiers du site | Site public |
| Relais vers Miningcore et vers l'administration | API publique, `/admin/` |
| Filtrage par adresse | Administration réservée |
| Limite de requêtes par adresse | Abus de l'API |
| Plafond de requêtes en cours et copie courte des réponses | Sans cela, l'API épuise les connexions PostgreSQL (mesuré, voir `Installation_serveur.md`) |
| Correctifs de sécurité rapides et automatiques | Pool publique |

## Comparaison

| | nginx | Caddy | HAProxy | Proxys Rust (Pingora) |
| --- | --- | --- | --- | --- |
| Langage | C | Go (mémoire sûre) | C | Rust (mémoire sûre) |
| Failles publiées en 2026 | 37 avis officiels, dont 26 de corruption ou lecture mémoire d'après leurs titres | Au moins 17 identifiants CVE suivis par Debian ; contournements de règles d'accès, API d'administration, FastCGI, déni de service | Déni de service (QUIC, HTTP/2, HTTP/1.1), un dépassement d'entier dans FastCGI | Non examiné |
| Fichiers du site | Oui | Oui | Non : il ne sert pas un dossier de fichiers | Selon le projet |
| Limite par adresse | Intégrée | **Absente** de la version standard (vérifié dans le code de la v2.11.9) | Intégrée | Selon le projet |
| Copie courte des réponses | Intégrée | **Absente** de la version standard | Intégrée | Selon le projet |
| Plafond de requêtes en cours | Intégré (refus au-delà) | Intégré (`unhealthy_request_count`, lu dans le code) | Intégré, avec file d'attente | Selon le projet |
| Certificat automatique | Outil séparé | Intégré | Outil séparé | Selon le projet |
| Correctifs par Ubuntu | Canal standard. Exemple : avis nginx du 18/11/2026, paquet Ubuntu corrigé le 19/11/2026 | Paquet Ubuntu 24.04 en version 2.6.2 ; correctifs listés pour Ubuntu Pro | Canal standard | Non empaquetés |
| Maturité | Très répandu | Répandu | Très répandu | River : son dépôt indique qu'aucune stabilité n'est garantie. Les autres sont de petits projets récents |

Points non vérifiés : la gravité réelle de chaque faille Caddy et HAProxy dans notre cas d'usage ; les versions de ces logiciels dans Ubuntu 26.04. Les fonctions indiquées pour HAProxy viennent de ma connaissance de sa documentation, pas d'une vérification du jour.

## nginx : ce qui nous concerne vraiment

Les 37 avis de 2026 portent presque tous sur des fonctions que notre configuration n'active pas : HTTP/2, HTTP/3, résolveur DNS et OCSP, tickets de session TLS, `ssl_early_data`, protocole PROXY, `map` avec expressions régulières, `alias`, proxys mail et flux, modules DAV, MP4, SSI, slice, charset, gRPC, SCGI et uWSGI.

Restent deux cas :

| Avis | Notre situation |
| --- | --- |
| Boucle infinie à la lecture du corps d'une requête en TLS 1.3 (CVE-2026-118899, déni de service) | Concernés. Corrigé dans le paquet Ubuntu 24.04 `1.24.0-2ubuntu7.20` ; le laboratoire a `7.21` |
| Dépassements dans le module de réécriture (CVE-2026-42945, CVE-2026-9256) | Nous utilisons une directive `rewrite`. Les conditions publiées de CVE-2026-42945 (captures `$1`, `$2`, suivie d'un autre `rewrite`, `if` ou `set`) ne sont pas réunies. Celles de CVE-2026-9256 n'ont pas pu être lues |

Mesures prises dans la configuration :

- `alias` remplacé par `root` ; liste des fonctions à ne pas activer écrite en tête du fichier.
- `rewrite` conservé, volontairement : sans lui, n'importe qui pouvait faire échouer ou modifier la copie partagée de `/api/pools` en ajoutant un paramètre (essayé : `?topMinersRange=4000000000` fait répondre Miningcore par une erreur 500).
- Tests refaits après ces changements : 14 contrôles du site, refus, plafond de connexions.

Ce qui limite les dégâts si le proxy était malgré tout compromis (vérifié en laboratoire) : son compte ne lit ni la configuration de Miningcore, ni les réglages de l'administration ; le jeton d'administration de Miningcore ne passe jamais par lui ; l'administration exige un mot de passe ; l'API d'administration de Miningcore n'est pas sur le port public.

## Caddy : ce que le passage demanderait

- Fournir autrement la limite par adresse et la copie courte : soit des extensions tierces (Caddy à recompiler, mises à jour à notre charge), soit un petit service Rust à nous, placé entre Caddy et Miningcore.
- Installer Caddy hors du canal standard d'Ubuntu et suivre ses mises à jour.
- Ses failles de 2026 sont surtout des contournements de règles d'accès. Dans notre montage, un contournement donnerait accès à la page de connexion de l'administration (encore protégée par mot de passe et blocage après 5 échecs), pas à l'API d'administration de Miningcore.

## Ce qui n'a pas pu être fait

Caddy 2.11.9 a été compilé depuis ses sources dans le laboratoire, mais **l'environnement de travail a refusé son exécution**. Aucun essai réel n'a donc eu lieu : la colonne Caddy repose sur la lecture de son code et des avis publiés, pas sur une mesure.

## Décision à prendre

| Option | Contenu |
| --- | --- |
| A (en place) | nginx, surface réduite, configuration testée, mises à jour automatiques d'Ubuntu |
| B | Caddy en façade + petit service Rust pour la limite par adresse et la copie courte. À essayer sur une machine où Caddy peut tourner avant tout choix |

## Sources

- Avis de sécurité nginx : https://nginx.org/en/security_advisories.html
- Avis Ubuntu nginx USN-9159-1 : https://osv.dev/vulnerability/USN-9159-1
- CVE-2026-42945 : https://www.openwall.com/lists/oss-security/2026/05/13/7
- Avis de sécurité Caddy : https://github.com/caddyserver/caddy/security/advisories
- Suivi Debian de Caddy : https://security-tracker.debian.org/tracker/caddy
- Avis Ubuntu Caddy USN-9260-1 : https://osv.dev/vulnerability/USN-9260-1
- Bulletins HAProxy : https://www.haproxy.com/blog/category/cve
- River : https://github.com/memorysafety/river
- Code de Caddy v2.11.9 (dossier `modules/caddyhttp`), lu le 08/12/2026
