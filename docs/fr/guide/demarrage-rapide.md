# Démarrage rapide

Le reste de la documentation est en anglais ; cette page suffit pour installer Bragnan et s’en
servir.

## Sur un serveur

Il faut Linux avec Docker et le plugin Compose (2.20 ou plus récent), 2 Go de mémoire et 10 Go de
disque. Téléchargez l’installateur d’une version, vérifiez-le, lisez-le, puis lancez-le :

```sh
v=<version>
base=https://github.com/<owner>/bragnan/releases/download/v$v
curl -fsSLO "$base/install.sh" -fsSLO "$base/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
less install.sh
chmod +x install.sh
./install.sh install --domain bragnan.example.org
```

Avec `--domain`, Caddy obtient un certificat pour ce nom : il lui faut les ports 80 et 443 et un
enregistrement DNS qui pointe vers le serveur. Derrière votre propre proxy inverse, utilisez
`--url https://bragnan.example.org --tls none` et redirigez cette adresse vers le port que
l’installateur affiche. Sans l’un ni l’autre, Bragnan répond sur `http://127.0.0.1:3000`, ce qui
suffit pour l’essayer sur cette machine.

L’installateur vérifie d’abord la machine et ne change rien s’il manque quelque chose. Sur une
machine qui fait déjà tourner d’autres services, il s’installe à côté sans y toucher.
`./install.sh check` fait seulement les vérifications, `--dry-run` montre ce qu’il ferait.

À la fin, il affiche un **lien d’installation à usage unique**. Ouvrez-le pour créer le premier
administrateur.

## Premiers pas

1. **Un modèle.** Dans **Paramètres → Modèles**, ajoutez un fournisseur (OpenAI, Anthropic, Gemini,
   Mistral, DeepSeek, OpenRouter, un serveur compatible OpenAI ou Ollama) avec sa clé. La clé est
   chiffrée et n’apparaît plus jamais en clair.
2. **Un budget.** Fixez un plafond en argent ou en jetons, pour l’instance, une personne ou un
   agent. Un budget strict refuse les appels qui le dépasseraient ; un budget souple alerte
   seulement.
3. **Une question.** Écrivez à l’assistant. Chaque étape de son travail apparaît en direct ; ce
   qui a un effet à l’extérieur (envoyer un courriel, dépenser, supprimer un fichier) attend votre
   accord dans la **Boîte de réception**.
4. **Vos appareils.** Appairez l’application mobile ou l’extension de navigateur depuis
   **Paramètres → Appareils → Appairer un appareil** : un code QR ou un lien, et l’empreinte de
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
