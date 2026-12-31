# Canopa : Verrouillage de session et fond d’écran.
# Traduction française : assistée par machine, à relire (machine-assisted, needs review).

## Lock screen

lock-title = Verrouillage Canopa
lock-heading = Déverrouiller la session
lock-subtitle = Saisissez votre mot de passe pour déverrouiller
lock-unlock = Déverrouiller
lock-continue = Continuer
lock-timed-out = La vérification a pris trop de temps. Réessayez.
lock-could-not-start = Impossible de vérifier le mot de passe pour le moment. Réessayez.
lock-failed = Mot de passe incorrect. Réessayez.
lock-cancelled = Changement de mot de passe annulé
lock-password-change-required = Changement de mot de passe requis
lock-password-expired = Votre mot de passe a expiré. Changez-le pour déverrouiller, ou annulez pour rester verrouillé.
lock-change-password = Changer le mot de passe
lock-cancel = Annuler

## Wallpaper picker

wallpaper-title = Fond d’écran
wallpaper-yours = Vos images
wallpaper-installed = Installées
wallpaper-add = Ajouter des images…
wallpaper-filter = Images
wallpaper-default-picture = Canopa
wallpaper-solid-color = Couleur unie
wallpaper-mixed = Différent sur chaque écran
wallpaper-displays = Écrans
wallpaper-all-displays = Tous les écrans
wallpaper-fit = Ajustement
wallpaper-fit-fill = Remplir
wallpaper-fit-fit = Adapter
wallpaper-fit-stretch = Étirer
wallpaper-fit-center = Centrer
wallpaper-revert = Restaurer
wallpaper-revert-all = Tout restaurer
wallpaper-looking = Recherche d’images…
wallpaper-slideshow = Diaporama
wallpaper-slideshow-ends = Choisir une image arrête le diaporama partout
wallpaper-unavailable = Le service de fond d’écran n’est pas actif
wallpaper-start = Démarrer
wallpaper-retry = Réessayer
wallpaper-starting = Démarrage…
wallpaper-start-failed = Le service de fond d’écran n’a pas pu démarrer
wallpaper-picture-failed = Impossible d’afficher cette image
wallpaper-change-failed = Impossible de changer le fond d’écran
wallpaper-add-failed = Impossible d’ajouter ces images
wallpaper-add-some-failed = Certaines images n’ont pas pu être ajoutées

## canopa-session
session-already-running = Une session graphique est déjà ouverte ; déconnectez-vous avant de démarrer Canopa
session-not-installed = Installez d’abord les paquets du bureau et du compositeur Canopa

## canopa-idle
idle-not-installed = { $program } n’est pas installé dans le PATH
idle-already-running = Le superviseur de mise en veille de Canopa est déjà lancé pour cet affichage
idle-locker-missing = Installez canopa-lock à côté de canopa-idle
idle-coordinator-unavailable = Le service de verrouillage et de veille de Canopa ne tourne pas pour la session choisie ; démarrez d’abord canopa-lock.service
idle-suspend-timeout = La demande de mise en veille a expiré
idle-config-missing = Aucune configuration Stasis ; créez-en une avec canopa idle init
idle-config-invalid = La configuration Stasis doit être un fichier ordinaire d’au plus 1 Mio
idle-stasis-exited = Stasis s’est arrêté : { $status }
idle-coordinator-stopped = Le service de verrouillage et de veille de Canopa s’est arrêté
