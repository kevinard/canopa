# Canopa : Saisie de code PIN et de phrase secrète.
# Traduction française : assistée par machine, à relire (machine-assisted, needs review).

## Passphrase dialog. GnuPG's own title, description, prompt and button
## labels are shown as sent, except its untranslated stock ones; these are Canopa's defaults and messages.

pinentry-title = Phrase secrète
pinentry-keyring-title = Trousseau
pinentry-window-title = { $name } · { $title }
pinentry-passphrase-required = Phrase secrète requise
pinentry-pin-required = Code PIN requis
pinentry-request-details = Détails de la demande
pinentry-key-details = Détails de la clé
pinentry-confirm-passphrase = Confirmer la phrase secrète
pinentry-unlock-openpgp-key = Déverrouiller la clé OpenPGP
pinentry-key-id = Identifiant de la clé
pinentry-subtitle-unlock = GnuPG a besoin de cette clé pour continuer
pinentry-subtitle-repeat = Saisissez à nouveau la même phrase secrète
pinentry-subtitle-repeat-empty = Laissez à nouveau vide pour n’utiliser aucune phrase secrète
pinentry-subtitle-confirm = Vérifiez cette demande avant de continuer
pinentry-requested-by = Demandé par { $name }
pinentry-confirmation-required = Confirmation requise
pinentry-message = Message
pinentry-default-prompt = Phrase secrète :
pinentry-default-ok = Continuer
pinentry-default-cancel = Annuler
pinentry-default-repeat-error = Les phrases secrètes ne correspondent pas. Réessayez.
pinentry-repeat-passphrase = Répétez la phrase secrète :
pinentry-details-back = Retour
pinentry-back = Retour
pinentry-quality-name = Qualité
pinentry-quality-unavailable = Impossible d’évaluer la force de cette phrase secrète.
pinentry-requesting-generated = Génération d’une phrase secrète…
pinentry-record-generated-first = Affichez et notez la phrase secrète générée avant de continuer.
pinentry-record-generated = Affichez et notez cette phrase secrète générée avant de continuer
pinentry-record-revealed = Notez cette phrase secrète avant de continuer
pinentry-generate-failed = Impossible de générer une phrase secrète.
pinentry-constraint-limit = Trop longue pour être vérifiée. La limite est de { $limit } octets.
pinentry-checking-requirements = Vérification de la phrase secrète…
pinentry-check-failed = Impossible de vérifier la phrase secrète. Réessayez ou annulez.
pinentry-length-limit = Trop longue. La limite est de { $limit } caractères.

pinentry-create-passphrase = Créer une phrase secrète
pinentry-subtitle-new = Elle protège votre clé et est irrécupérable en cas d’oubli
pinentry-subtitle-forgotten = Une phrase secrète oubliée est irrécupérable
pinentry-confirm-deletion = Confirmer la suppression
pinentry-unlock = Déverrouiller
pinentry-fact-key = Clé
pinentry-fact-request = Demande
pinentry-fact-requested-by = Demandé par
pinentry-fact-requirements = Exigences
pinentry-strength-rejected = Trop faible pour être acceptée. Ajoutez des mots sans rapport.
pinentry-strength-weak = Faible. Ajoutez d’autres mots sans rapport.
pinentry-strength-fair = Moyenne. Ajoutez un autre mot sans rapport.
pinentry-strength-good = Bonne. Un mot sans rapport de plus la renforce.
pinentry-strength-strong = Phrase secrète robuste
pinentry-strength-hint = Plusieurs mots sans rapport font une phrase secrète solide
pinentry-incorrect-passphrase = Phrase secrète incorrecte. Réessayez.
pinentry-subtitle-permanent = Cette action est irréversible
pinentry-delete-key = Supprimer la clé secrète ?
pinentry-delete = Supprimer la clé
pinentry-generate = Générer une phrase secrète
pinentry-incorrect-passphrase-left = { $count ->
    [one] Phrase secrète incorrecte. 1 essai restant.
   *[other] Phrase secrète incorrecte. { $count } essais restants.
}
pinentry-incorrect-pin = Code PIN incorrect. Réessayez.
pinentry-incorrect-pin-left = { $count ->
    [one] Code PIN incorrect. 1 essai restant.
   *[other] Code PIN incorrect. { $count } essais restants.
}
pinentry-generated-long = { $count } caractères. Utilisez les flèches pour tout voir.
