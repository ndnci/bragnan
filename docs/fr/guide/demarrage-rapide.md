# Démarrage rapide

Le reste de la documentation est en anglais ; cette page suffit pour installer Bragnan et s’en
servir.

<a href="../../demo/" target="_blank">Essayez d’abord la démo</a>, dans votre navigateur : la
vraie interface avec des données fictives, sans rien installer. Ce que vous y changez disparaît
quand vous partez. Elle s’ouvre dans la langue de votre navigateur.

## L’essayer en une commande

Avec Docker (ou Podman), sur n’importe quelle machine, un seul conteneur contient PostgreSQL,
l’API, le worker et l’application web, et toutes les données sont dans un seul volume :

```sh
docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan
docker exec -it bragnan bragnan admin create --email vous@example.org --name "Votre nom"
```

Ouvrez `http://localhost:3000` et connectez-vous.

## Sur votre ordinateur

Votre Bragnan peut vivre sur votre PC, sans louer de serveur : [l'app pour ordinateur](../../guide/desktop.md#install-bragnan-itself-on-this-computer) l'installe
sans aucune commande. À la main, voir [Windows](../../operations/install-windows.md),
[Mac](../../operations/install-mac.md) ou [Linux](../../operations/install-linux.md) (en anglais). Il répond quand le PC est allumé.

## Sur un serveur, avec votre domaine

```sh
curl -fsSL @INSTALL_URL@ | sudo bash
```

<!-- if-short-install -->
::: details Un souci avec @INSTALL_HOST@ ?
Le même installateur, directement depuis la dernière version publiée sur GitHub :

```sh
curl -fsSL @REPOSITORY@/releases/latest/download/install.sh | sudo bash
```

@INSTALL_HOST@ ne fait que rediriger vers ce fichier, et dans les deux cas l’installateur se
vérifie avec le `SHA256SUMS` de la version.
:::
<!-- /if-short-install -->

L’installateur demande le nom de domaine (vide : cette machine seulement), vérifie la machine et
propose d’installer Docker et Compose s’ils manquent. Avec un domaine, Caddy obtient un
certificat : il lui faut les ports 80 et 443 et un enregistrement DNS qui pointe vers le serveur ;
s’il manque, l’installateur affiche ce qu’il faut créer.
Si un autre serveur web occupe ces ports, il propose de s’installer derrière lui. Sur une machine
qui fait déjà tourner d’autres services, il s’installe à côté sans y toucher.

Il crée ensuite le premier administrateur (ou, si vous préférez, affiche un lien à usage unique
pour le faire dans le navigateur) et termine sur l’adresse à ouvrir. Pour vérifier le script
avant de le lancer, et pour toutes les options, voir [Installing](../../operations/install.md)
(en anglais).

| | Un conteneur | Installateur |
|---|---|---|
| Il faut | un moteur de conteneurs | Linux, Docker avec Compose (proposés) |
| HTTPS | votre proxy ou votre plateforme | Caddy, ou votre proxy |
| Bac à sable de code, navigateur, voix | non | oui |
| Services durcis un par un | non | oui |

## Premiers pas

1. **Un modèle.** Dans **Mon Bragnan → Modèles**, ajoutez un fournisseur (OpenAI, Anthropic, Gemini,
   Mistral, DeepSeek, OpenRouter, Vercel AI Gateway et bien d’autres, un serveur compatible OpenAI
   ou Ollama) avec sa clé. La clé est
   chiffrée et n’apparaît plus jamais en clair.
2. **Un budget.** Fixez un plafond en argent ou en jetons, pour l’instance, une personne ou
   Bragnan. Un budget strict refuse les appels qui le dépasseraient ; un budget souple alerte
   seulement.
3. **Une question.** Écrivez à l’assistant. Chaque étape de son travail apparaît en direct ; ce
   qui a un effet à l’extérieur (envoyer un courriel, dépenser, supprimer un fichier) attend votre
   accord dans la **Boîte de réception**.
4. **Vos appareils.** Appairez l’application mobile ou l’extension de navigateur depuis
   **Mon Bragnan → Appareils → Appairer un appareil** : un code QR ou un lien, et l’empreinte de
   l’instance à comparer.

## Sauvegardes et mises à jour

```sh
./install.sh backup --age-recipient age1…   # base, fichiers et clé maîtresse, chiffrés
./install.sh update --version <version>      # sauvegarde d’abord, puis met à jour
./install.sh restore FICHIER                 # garde l’ancienne base à côté
```

Gardez la clé maîtresse en lieu sûr : sans elle, les secrets d’une sauvegarde sont illisibles.

## Sur Coolify, Dokploy ou OpenShip

Des modèles pour ces plateformes sont dans `deploy/platforms` : voir
[Coolify, Dokploy, OpenShip](../../operations/platforms.md) (en anglais).

## Pour aller plus loin

- [Installer](../../operations/install.md) : toutes les options de l’installateur.
- [Ce qu’est Bragnan](../../guide/what-is-bragnan.md) et
  [le tour des fonctionnalités](../../guide/features.md).
- [L’API](../../reference/api.md), pour vos scripts.
