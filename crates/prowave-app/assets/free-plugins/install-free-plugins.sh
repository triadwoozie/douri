#!/bin/sh
# Dori (Pro Wave): free plug-in installer.
#
# Downloads each plug-in from its maker's own server over HTTPS and installs it.
# Nothing here is re-hosted. Read it before you run it.
#
#   sh install-free-plugins.sh                 install everything it can fetch (asks first)
#   sh install-free-plugins.sh --kind synth    only synths   (--kind effect: only effects)
#   sh install-free-plugins.sh --only id,id    only these ids
#   sh install-free-plugins.sh --list          print the catalog and stop
#   sh install-free-plugins.sh --dry-run       download and unpack, install nothing
#   --gui                                      no terminal: one macOS password dialog
#   --yes                                      do not ask before starting
#   --resolve                                  print id, download address, time found; install nothing
#   --allow-unverified                         explicitly permit downloads without a pinned SHA-256
#
# Download addresses come from links.tsv on the site, which a server job refreshes from the
# makers' pages. Format: id<TAB>https_url<TAB>unix_timestamp<TAB>sha256_hex.
# PROWAVE_LINKS=off skips links.tsv; PROWAVE_LINKS=<https://...> reads another manifest.
# PROWAVE_LINKS overrides MUST still supply valid 64-hex SHA-256 hashes in column 4 (or via
# PROWAVE_SHA256_MANIFEST, formatted as id<TAB>sha256_hex). Missing or mismatched hashes abort
# and delete the downloaded temp file unless --allow-unverified is explicitly passed.
# Only https:// URLs are allowed.
#
# Installers (.pkg) need the Mac password once (via sudo or macOS auth dialog), scoped strictly
# to running the verified installer(s). Loose plug-ins are copied to
# ~/Library/Audio/Plug-Ins (Components and VST3), no password.
# What it installs is listed in ~/Library/Application Support/prowave-free-plugins/installed.tsv
# for the uninstaller (uninstall-free-plugins.sh).

DEFAULT_KIND="all"
# ids chosen on the download page (comma separated). Empty: everything of DEFAULT_KIND.
DEFAULT_ONLY=""
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15"
TAB="$(printf '\t')"

# id, kind, name, maker, mode, tag, page, description, source, pattern, pick
# mode auto: fetch `source`; with a pattern, `source` is a page and the file is the
# first (or last, see pick) link on it that matches. mode manual: open `page`.
catalog() {
cat <<'PROWAVE_CATALOG_END'
digital-suburban-dexed	synth	Dexed	Digital Suburban	auto		https://github.com/asb2m10/dexed/releases	Yamaha DX7 FM synth. Open source.	https://api.github.com/repos/asb2m10/dexed/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/Dexed-[0-9.]+-macOS\.dmg"	first
distrho-cardinal	synth	Cardinal	DISTRHO	auto		https://github.com/DISTRHO/Cardinal/releases	Virtual modular synthesizer. Open source.	https://api.github.com/repos/DISTRHO/Cardinal/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/Cardinal-macOS-universal-[0-9.]+\.pkg"	first
djw-audio-dw-303	synth	DW-303	DJW Audio	auto		https://djwaudio.co/#dw-303	Bass line synthesizer with step sequencer, accent and slide. Open source.	https://djwaudio.co/api/download.php?product=dw-303&platform=mac		first
fablesynth-fablesynth-bl-1	synth	FableSynth BL-1	FableSynth	auto		https://fablesynth.com	Acid bass on the FableSynth wavetable engine.	https://api.github.com/repos/georgi/fablesynth/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/FableSynth-BL1-macOS\.zip"	first
fablesynth-fablesynth-sq-4	synth	FableSynth SQ-4	FableSynth	auto		https://fablesynth.com	Session that plays the FableSynth instruments.	https://api.github.com/repos/georgi/fablesynth/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/FableSynth-SQ4-macOS\.zip"	first
fablesynth-fablesynth-wt-1	synth	FableSynth WT-1	FableSynth	auto		https://fablesynth.com	Wavetable synth.	https://api.github.com/repos/georgi/fablesynth/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/FableSynth-macOS\.zip"	first
full-bucket-music-blooo	synth	Blooo	Full Bucket Music	auto		https://www.fullbucket.de/music/blooo.html	Classic subtractive synth, up to 64 voices.	https://www.fullbucket.de/music/blooo.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-brokenmini	synth	BrokenMini	Full Bucket Music	auto		https://www.fullbucket.de/music/brokenmini.html	Simulates an unknown, obscure synth from the 1970s. Broken on purpose.	https://www.fullbucket.de/music/brokenmini.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-bucket-one	synth	Bucket ONE	Full Bucket Music	auto		https://www.fullbucket.de/music/bucketone.html	Simulates the Crumar BIT 01/99 (1985).	https://www.fullbucket.de/music/bucketone.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-bucketpops	synth	BucketPops	Full Bucket Music	auto		https://www.fullbucket.de/music/bucketpops.html	Simulates the Korg Mini Pops-7 rhythm machine (1966).	https://www.fullbucket.de/music/bucketpops.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-deputy	synth	Deputy	Full Bucket Music	auto		https://www.fullbucket.de/music/deputy.html	String machine and early polyphonic synth.	https://www.fullbucket.de/music/deputy.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-drumtraqs	synth	DrumTraqs	Full Bucket Music	auto		https://www.fullbucket.de/music/drumtraqs.html	Simulates the Sequential Circuits Drumtraks drum computer (1983).	https://www.fullbucket.de/music/drumtraqs.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fb-3100	synth	FB-3100	Full Bucket Music	auto		https://www.fullbucket.de/music/fb3100.html	Simulates the Korg PS-3100 (1977).	https://www.fullbucket.de/music/fb3100.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fb-3200	synth	FB-3200	Full Bucket Music	auto		https://www.fullbucket.de/music/fb3200.html	Simulates the Korg PS-3200 (1978).	https://www.fullbucket.de/music/fb3200.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fb-3300	synth	FB-3300	Full Bucket Music	auto		https://www.fullbucket.de/music/fb3300.html	Simulates the Korg PS-3300 (1977).	https://www.fullbucket.de/music/fb3300.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fb-7999	synth	FB-7999	Full Bucket Music	auto		https://www.fullbucket.de/music/fb7999.html	Simulates the Korg DW-6000 and DW-8000.	https://www.fullbucket.de/music/fb7999.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fb3	synth	FB3	Full Bucket Music	auto		https://www.fullbucket.de/music/fb3.html	Simulates the Kawai K3 (1986).	https://www.fullbucket.de/music/fb3.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fury68	synth	Fury68	Full Bucket Music	auto		https://www.fullbucket.de/music/fury68.html	Simulates the Korg Poly-61 (1982).	https://www.fullbucket.de/music/fury68.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fury800	synth	Fury800	Full Bucket Music	auto		https://www.fullbucket.de/music/fury800.html	Simulates the Korg Poly-800 (1983).	https://www.fullbucket.de/music/fury800.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-kern	synth	Kern	Full Bucket Music	auto		https://www.fullbucket.de/music/kern.html	Polyphonic synth built to be run from a MIDI keyboard controller.	https://www.fullbucket.de/music/kern.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-matriq-six	synth	Matriq-Six	Full Bucket Music	auto		https://www.fullbucket.de/music/matriqsix.html	Simulates the Oberheim Matrix 6R (1985). Prototype version.	https://www.fullbucket.de/music/matriqsix.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-modulair	synth	ModulAir	Full Bucket Music	auto		https://www.fullbucket.de/music/modulair.html	Modular polyphonic synth.	https://www.fullbucket.de/music/modulair.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-monofury	synth	MonoFury	Full Bucket Music	auto		https://www.fullbucket.de/music/monofury.html	Simulates the Korg Mono/Poly.	https://www.fullbucket.de/music/monofury.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-mps	synth	MPS	Full Bucket Music	auto		https://www.fullbucket.de/music/mps.html	Polyphonic synth with a small set of parameters.	https://www.fullbucket.de/music/mps.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-nabla	synth	Nabla	Full Bucket Music	auto		https://www.fullbucket.de/music/nabla.html	Simulates the Korg Delta DL-50 strings synth (1979).	https://www.fullbucket.de/music/nabla.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-ny	synth	NY	Full Bucket Music	auto		https://www.fullbucket.de/music/ny.html	Simulates the Korg Lambda ES-50 polyphonic ensemble (1979).	https://www.fullbucket.de/music/ny.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-oxid	synth	Oxid	Full Bucket Music	auto		https://www.fullbucket.de/music/oxid.html	Simulates the ARP Omni-2 (1970s).	https://www.fullbucket.de/music/oxid.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-paralogy	synth	Paralogy	Full Bucket Music	auto		https://www.fullbucket.de/music/paralogy.html	Simulates the Crumar Trilogy and Stratus.	https://www.fullbucket.de/music/paralogy.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-pecs	synth	PECS	Full Bucket Music	auto		https://www.fullbucket.de/music/pecs.html	Based on the Korg PE-2000 string machine (1976).	https://www.fullbucket.de/music/pecs.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-qyooo	synth	Qyooo	Full Bucket Music	auto		https://www.fullbucket.de/music/qyooo.html	Three filters with scene morphing, three oscillators.	https://www.fullbucket.de/music/qyooo.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-ragnarok2	synth	Ragnarok2	Full Bucket Music	auto		https://www.fullbucket.de/music/ragnarok.html	Simulates a one-of-a-kind custom analog synth from 1980.	https://www.fullbucket.de/music/ragnarok.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-scrooo	synth	Scrooo	Full Bucket Music	auto		https://www.fullbucket.de/music/scrooo.html	Spectral formant synth.	https://www.fullbucket.de/music/scrooo.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-sixtraq	synth	SixTraq	Full Bucket Music	auto		https://www.fullbucket.de/music/sixtraq.html	Simulates the Sequential Circuits Six-Trak (1984).	https://www.fullbucket.de/music/sixtraq.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-stigma	synth	Stigma	Full Bucket Music	auto		https://www.fullbucket.de/music/stigma.html	Simulates the Korg Sigma KP-30 (1979).	https://www.fullbucket.de/music/stigma.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-tricent	synth	Tricent	Full Bucket Music	auto		https://www.fullbucket.de/music/tricent.html	Simulates the Korg Trident mkII (1982).	https://www.fullbucket.de/music/tricent.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-whispair	synth	WhispAir	Full Bucket Music	auto		https://www.fullbucket.de/music/whispair.html	Three wavetable oscillators, all parameters on one page.	https://www.fullbucket.de/music/whispair.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
jas-i-khorlo	synth	Khorlo	JAS-I	manual	Needs account	https://www.jas-i.com/khorlo/	Synth built on rotating physical modelling. Beta.			
knightsnare-knight-strings-74	synth	Knight Strings 74	Knightsnare	manual		https://knightsnare.com/	String machine.			
knightsnare-knight8000	synth	Knight8000	Knightsnare	manual		https://knightsnare.com/	Analog-style drum machine with tuning, patterns and MIDI.			
knightsnare-knight9000	synth	Knight9000	Knightsnare	manual		https://knightsnare.com/	Drum machine in the style of a vintage rhythm composer.			
krakli-arminator2	synth	Arminator2	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	The original Arminator.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=Arminator2026_OldStyle\.zip	first
krakli-arminator26	synth	Arminator26	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	Revised Arminator: new interface, new features, Random.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=Arminator26_NewStyle\.zip	first
krakli-cygnus-26	synth	Cygnus 26	Krakli	auto		https://www.krakli.com/	New version of Cygnus, with a sampler module in place of the soundfont oscillator.	https://www.krakli.com/	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=Cygnus%2026\.zip	first
krakli-k1ks	synth	K1Ks	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	3 oscillators, 2 filters, multiple envelopes and LFOs.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=K1Ks\.zip	first
krakli-klatch	synth	Klatch	Krakli	auto		https://www.krakli.com/	Scanned synthesis: objects interact and change the sound over time. Randomize.	https://www.krakli.com/	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=Klatch\.zip	first
krakli-krakli-tone	synth	Krakli-Tone	Krakli	auto		https://www.krakli.com/	Home organ.	https://www.krakli.com/	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=Krakli-Tone\.zip	first
krakli-kxtra	synth	KXtra	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	Hybrid FM synth with configurable operators and a randomizer.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=KXtra\.zip	first
krakli-rmpx	synth	RMPx	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	Physical modelling, FM and supersaw oscillator sections.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=RMPX\.zip	first
krakli-s5	synth	S5	Krakli	auto		https://www.krakli.com/	Ensemble keyboard: part organ, part string machine, part polysynth.	https://www.krakli.com/	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=S5\.zip	first
krakli-sk7	synth	SK7	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	Styled after a 1970s synth.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=SK7\.zip	first
krakli-stringz3	synth	Stringz3	Krakli	auto		https://www.krakli.com/	Physical modelling, with a randomizer and a workbench page.	https://www.krakli.com/	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=Stringz3\.zip	first
krakli-xakt	synth	Xakt	Krakli	auto		https://www.krakli.com/copy-of-they-re-here	Combines two additive waveforms. Randomize.	https://www.krakli.com/copy-of-they-re-here	https://www\.krakli\.com/_files/archives/[a-z0-9_]+\.zip\?dn=XAKT\.zip	first
lemus-ro-drums-808	synth	ro-drums-808	Lemus	auto		https://github.com/lemus-dev/lemus/releases	Roland TR-808 model; MIDI plays the voices. Without your own CPU ROM there is no sequencer. Open source, beta.	https://api.github.com/repos/lemus-dev/lemus/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ro-drums-808-[0-9.]+-mac\.pkg"	first
lemus-ro-drums-909	synth	ro-drums-909	Lemus	auto		https://github.com/lemus-dev/lemus/releases	Roland TR-909 model; MIDI plays the voices. Without your own program ROM there is no sequencer. Open source.	https://api.github.com/repos/lemus-dev/lemus/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ro-drums-909-[0-9.]+-mac\.pkg"	first
lemus-ro-mono-101	synth	ro-mono-101	Lemus	auto		https://github.com/lemus-dev/lemus/releases	Roland SH-101 model. Without your own CPU ROM it plays from MIDI only (voice mode). Open source, beta.	https://api.github.com/repos/lemus-dev/lemus/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ro-mono-101-[0-9.]+-mac\.pkg"	first
lemus-ro-mono-303	synth	ro-mono-303	Lemus	auto		https://github.com/lemus-dev/lemus/releases	Roland TB-303 model. Without your own CPU ROM it plays from MIDI only (voice mode). Open source.	https://api.github.com/repos/lemus-dev/lemus/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ro-mono-303-[0-9.]+-mac\.pkg"	first
lemus-ac-digital-vc	synth	ac-digital-vc	Lemus	auto	Needs ROM	https://github.com/lemus-dev/lemus/releases	Access Virus C: runs the real firmware, so it is silent until you add your own Virus C ROM. Open source, beta.	https://api.github.com/repos/lemus-dev/lemus/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ac-digital-vc-[0-9.]+-mac\.pkg"	first
majetone-pantomime-4	synth	Pantomime 4	Majetone	auto		https://majetone.com/download	Synth. Its sample library (1.2 GB) is a separate download on the maker's page.	https://majetone.com/downloads/p4-mac		first
midilab-jc303	synth	JC303	midilab	auto		https://github.com/midilab/jc303/releases	Roland TB-303 bass line clone. Open source.	https://api.github.com/repos/midilab/jc303/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/jc303-[0-9.]+-macos[_-]universal-plugins\.zip"	first
oxo-music-oxo-synth2	synth	Oxo Synth2	Oxo Music	auto		https://oxo-music.com/products/oxo_synth2	Synth by Oxo Music.	https://oxo-music.com/downloads/OxoSynth2-1.1.8-16-macOS.dmg		first
phantomexposure-sprite-spores	synth	Sprite Spores	Phantomexposure	manual		https://phantomexposure.gumroad.com/sprite-spores	Synth modelled on several retro sound chips.			
plugdata-team-plugdata	synth	plugdata	plugdata team	auto		https://github.com/plugdata-team/plugdata/releases	Visual patching environment based on Pure Data. Installs instrument, effect and MIDI versions. Open source.	https://api.github.com/repos/plugdata-team/plugdata/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/plugdata-macOS-Universal\.pkg"	first
socalabs-organ	synth	Organ	SocaLabs	auto		https://socalabs.com/synths/organ/	Tonewheel organ with drawbars, vibrato and chorus.	https://socalabs.com/files/get.php?id=Organ.pkg		first
socalabs-papu	synth	PAPU	SocaLabs	auto		https://socalabs.com/synths/papu/	Nintendo Game Boy sound chip.	https://socalabs.com/files/get.php?id=PAPU.pkg		first
socalabs-piano	synth	Piano	SocaLabs	auto		https://socalabs.com/synths/piano/	Simple sampled piano.	https://socalabs.com/files/get.php?id=Piano.pkg		first
socalabs-rp2a03	synth	RP2A03	SocaLabs	auto		https://socalabs.com/synths/rp2a03/	Nintendo Entertainment System sound chip.	https://socalabs.com/files/get.php?id=RP2A03.pkg		first
socalabs-sid	synth	SID	SocaLabs	auto		https://socalabs.com/synths/commodore-64-sid/	Commodore 64 sound chip, 8 voices.	https://socalabs.com/files/get.php?id=SID.pkg		first
socalabs-sn76489	synth	SN76489	SocaLabs	auto		https://socalabs.com/synths/sn76489/	Sega Master System sound chip.	https://socalabs.com/files/get.php?id=SN76489.pkg		first
socalabs-voc	synth	Voc	SocaLabs	auto		https://socalabs.com/synths/voc-vocal-synth/	Vocal synth: vowel sounds and vocal-like tones.	https://socalabs.com/files/get.php?id=Voc.pkg		first
socalabs-wavetable	synth	Wavetable	SocaLabs	auto		https://socalabs.com/synths/wavetable/	Wavetable synth: 2 wavetable oscillators, 150 wavetables, 5 effects.	https://socalabs.com/files/get.php?id=Wavetable.pkg		first
squish-labs-ok-instruments-mkii	synth	OK Instruments MKII	Squish Labs	manual		https://squishlabs.gumroad.com/l/okinstruments	Instrument by Squish Labs. The free Gumroad checkout gives its licence key.			
surge-synth-team-monique	synth	Monique	Surge Synth Team	auto		https://github.com/surge-synthesizer/monique-monosynth/releases	Monophonic synth for bass and lead. Open source.	https://api.github.com/repos/surge-synthesizer/monique-monosynth/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/moniquemonosynth-macOS-[^"]+\.dmg"	first
surge-synth-team-ob-xf	synth	OB-Xf	Surge Synth Team	auto		https://github.com/surge-synthesizer/OB-Xf/releases	Inspired by the Oberheim OB-X. Continues OB-Xd. Open source.	https://api.github.com/repos/surge-synthesizer/OB-Xf/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ob-xf-macOS-v[0-9.]+\.dmg"	first
surge-synth-team-surge-xt	synth	Surge XT	Surge Synth Team	auto		https://surge-synthesizer.github.io/downloads/	Hybrid synthesizer. Open source.	https://api.github.com/repos/surge-synthesizer/releases-xt/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/surge-xt-macOS-[0-9.]+\.dmg"	first
tal-software-tal-noisemaker	synth	TAL-NoiseMaker	TAL Software	auto		https://tal-software.com/products/tal-noisemaker	Virtual analog synth.	https://tal-software.com/products/tal-noisemaker	[^"]*/downloads/plugins/TAL-NoiseMaker-installer_macos\.zip	first
temecula-dsp-nibbi	synth	NIBBI	Temecula DSP	auto		https://www.temeculadsp.com/nibbi	Sampler, tape looper and chopper adapted from the CHOMPI firmware, with an S950 12-bit mode.	https://assets.temeculadsp.com/installers/nibbi/TemeculaDSPNibbi_latest.pkg		first
thewavewarden-odin-2	synth	Odin 2	TheWaveWarden	auto		https://thewavewarden.com/odin2	24-voice polyphonic synth. Open source.	https://api.github.com/repos/TheWaveWarden/odin2/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/Odin2[0-9.]+MacInstaller\.pkg"	first
tilr-ripplerx	synth	RipplerX	tilr	auto		https://github.com/tiagolr/ripplerx/releases	Physically modeled synth. Open source.	https://api.github.com/repos/tiagolr/ripplerx/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ripplerx-macos-v[0-9.]+\.zip"	first
u-he-podolski	synth	Podolski	u-he	auto		https://u-he.com/products/podolski/	Straightforward, CPU-efficient virtual analog synth.	https://u-he.com/products/podolski/	https://dl\.u-he\.com/releases/Podolski_[^"]*_Mac\.zip	first
u-he-triple-cheese	synth	Triple Cheese	u-he	auto		https://u-he.com/products/triplecheese/	Comb filter synth.	https://u-he.com/products/triplecheese/	https://dl\.u-he\.com/releases/TripleCheese_[^"]*_Mac\.zip	first
u-he-tyrell-n6	synth	Tyrell N6	u-he	auto		https://u-he.com/products/tyrelln6/	Virtual analog synth.	https://u-he.com/products/tyrelln6/	https://dl\.u-he\.com/releases/TyrellN6_[^"]*_Mac\.zip	first
u-he-zebralette-3	synth	Zebralette 3	u-he	manual		https://u-he.com/products/zebralette3/	One-oscillator synth from u-he's Zebra line.			
ymck-magical-8bit-plug-2	synth	Magical 8bit Plug 2	YMCK	auto		https://ymck.net/app/magical-8bit-plug-en	Chiptune synth: the pulse, triangle and noise tones of 8-bit consoles. Open source.	https://ymck.net/app/magical-8bit-plug-en	/data/magical8bitplug/Magical8bitPlug2-mac-[0-9]+\.zip	first
ymck-magicalfdsplug	synth	MagicalFDSPlug	YMCK	auto		https://ymck.net/app/magical-fds-plug	Famicom Disk System sound.	https://ymck.net/data/magicalFDSplug/MagicalFDSPlug-mac.zip		first
13x-audio-colony	effect	Colony	13x Audio	auto		https://13x.audio/products/colony	Multi-effect: eleven effects, from tape and fuzz to stutter and shimmer, moved together by one Energy control.	https://13x.audio/api/download/colony?os=macos		first
13x-audio-loft	effect	LOFT	13x Audio	auto		https://13x.audio/products/loft	Vintage reverb. The tail follows a curve you draw, in time with the project and in its key.	https://13x.audio/api/download/loft?os=macos		first
adb-records-adb-smart-eq	effect	ADB Smart EQ	ADB Records	auto		https://adbrecords.com/adbsmarteq/	Adaptive EQ: four engines correct resonances and tonal balance, plus a 12-band manual EQ.	https://api.github.com/repos/adbrecords/ADB-Smart-EQ/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/ADB_Smart_EQ_[0-9.]+_macOS\.zip"	first
airwindows-airwindows-consolidated	effect	Airwindows Consolidated	Airwindows	auto		https://github.com/baconpaul/airwin2rack/releases	The Airwindows effects in one plug-in. Open source.	https://api.github.com/repos/baconpaul/airwin2rack/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/airwindows-consolidated-macOS-[^"]+\.dmg"	first
analog-obsession-mastertone	effect	MasterTone	Analog Obsession	auto		https://www.patreon.com/analogobsession	Transformer-balanced active Baxandall EQ.	https://analogobsession.com/wp-content/uploads/2026/11/MasterTone_1.1.pkg		first
analog-obsession-rare	effect	Rare	Analog Obsession	auto		https://analogobsession.com/bundles/	Vintage program equalizer.	https://analogobsession.com/wp-content/uploads/2023/10/RB_Rare_1.0.pkg		first
analog-obsession-rarese	effect	RareSE	Analog Obsession	auto		https://analogobsession.com/bundles/	Vintage program equalizer with separate left/mid and right/side units.	https://analogobsession.com/wp-content/uploads/2023/10/RB_RareSE_1.0.pkg		first
auburn-sounds-couture	effect	Couture	Auburn Sounds	auto	Free edition	https://www.auburnsounds.com/products/Couture.html	Dynamics: transient shaping.	https://www.auburnsounds.com/products/Couture.html	[^"]*downloads/Couture-FREE-[0-9.]+\.zip	first
auburn-sounds-graillon-3	effect	Graillon 3	Auburn Sounds	auto	Free edition	https://www.auburnsounds.com/products/Graillon.html	Live voice changer and pitch correction.	https://www.auburnsounds.com/products/Graillon.html	[^"]*downloads/Graillon-FREE-[0-9.]+\.zip	first
auburn-sounds-inner-pitch-2	effect	Inner Pitch 2	Auburn Sounds	auto	Free edition	https://www.auburnsounds.com/products/InnerPitch.html	Pitch changer.	https://www.auburnsounds.com/products/InnerPitch.html	[^"]*downloads/Inner-Pitch-FREE-[0-9.]+\.zip	first
auburn-sounds-lens	effect	Lens	Auburn Sounds	auto	Free edition	https://www.auburnsounds.com/products/Lens.html	Multiband compander.	https://www.auburnsounds.com/products/Lens.html	[^"]*downloads/Lens-FREE-[0-9.]+\.zip	first
auburn-sounds-panagement-2	effect	Panagement 2	Auburn Sounds	auto	Free edition	https://www.auburnsounds.com/products/Panagement.html	Binaural panning, distance and reverb.	https://www.auburnsounds.com/products/Panagement.html	[^"]*downloads/Panagement-FREE-[0-9.]+\.zip	first
auburn-sounds-renegate	effect	Renegate	Auburn Sounds	auto	Free edition	https://www.auburnsounds.com/products/Renegate.html	Gate.	https://www.auburnsounds.com/products/Renegate.html	[^"]*downloads/Renegate-FREE-[0-9.]+\.zip	first
audio-damage-roughrider3	effect	RoughRider3	Audio Damage	manual		https://www.audiodamage.com/pages/roughrider3	Character compressor with sidechain input. The download is an installer app.			
audio-damage-shinronin	effect	ShinRonin	Audio Damage	manual		https://www.audiodamage.com/pages/shin-ronin	Modular filter and delay. The download is an installer app.			
blue-cat-audio-chorus	effect	Chorus	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_Chorus/	Chorus, from light ensemble to deep modulation.	https://www.bluecataudio.com/Products/Product_Chorus/	[^"]*BlueCatChorus\.dmg	first
blue-cat-audio-flanger	effect	Flanger	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_Flanger/	Flanger.	https://www.bluecataudio.com/Products/Product_Flanger/	[^"]*BlueCatFlanger\.dmg	first
blue-cat-audio-free-amp	effect	Free Amp	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_FreeAmp/	Guitar and bass amp simulation, four amp models.	https://www.bluecataudio.com/Products/Product_FreeAmp/	[^"]*BlueCatFreeAmp\.dmg	first
blue-cat-audio-freeceiver	effect	Freeceiver	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_Freeceiver/	Receives audio or MIDI sent over the network by Blue Cat's Connector.	https://www.bluecataudio.com/Products/Product_Freeceiver/	[^"]*BlueCatFreeceiver\.dmg	first
blue-cat-audio-freqanalyst	effect	FreqAnalyst	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_FreqAnalyst/	Spectrum analyzer.	https://www.bluecataudio.com/Products/Product_FreqAnalyst/	[^"]*BlueCatFreqAnalyst\.dmg	first
blue-cat-audio-gain	effect	Gain	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_GainSuite/	Gain utilities that can link several tracks.	https://www.bluecataudio.com/Products/Product_GainSuite/	[^"]*BlueCatGainSuite\.dmg	first
blue-cat-audio-phaser	effect	Phaser	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_Phaser/	Modeled after vintage analog phaser circuits.	https://www.bluecataudio.com/Products/Product_Phaser/	[^"]*BlueCatPhaser\.dmg	first
blue-cat-audio-triple-eq	effect	Triple EQ	Blue Cat Audio	auto		https://www.bluecataudio.com/Products/Product_TripleEQ/	3-band semi-parametric equalizer.	https://www.bluecataudio.com/Products/Product_TripleEQ/	[^"]*BlueCatTripleEQ\.dmg	first
chowdsp-byod	effect	BYOD	chowdsp	auto		https://chowdsp.com/products.html	Build-your-own guitar distortion from modules. Open source.	https://chowdsp.com/products.html	https://github\.com/[^"/]+/[^"/]+/releases/download/[^"]+/BYOD-Mac[^"]*\.dmg	first
chowdsp-chow-tape-model	effect	CHOW Tape Model	chowdsp	auto		https://chowdsp.com/products.html	Analog tape machine model. Open source.	https://chowdsp.com/products.html	https://github\.com/[^"/]+/[^"/]+/releases/download/[^"]+/ChowTapeModel-Mac[^"]*\.dmg	first
chowdsp-chowcentaur	effect	ChowCentaur	chowdsp	auto		https://chowdsp.com/products.html	Klon Centaur overdrive pedal model. Open source.	https://chowdsp.com/products.html	https://github\.com/[^"/]+/[^"/]+/releases/download/[^"]+/ChowCentaur-Mac[^"]*\.dmg	first
chowdsp-chowmatrix	effect	ChowMatrix	chowdsp	auto		https://chowdsp.com/products.html	Delay built from a tree of delay lines. Open source.	https://chowdsp.com/products.html	https://github\.com/[^"/]+/[^"/]+/releases/download/[^"]+/ChowMatrix-Mac[^"]*\.dmg	first
chowdsp-chowmultitool	effect	ChowMultiTool	chowdsp	auto		https://chowdsp.com/products.html	EQ, waveshaper, band splitter and other tools in one. Open source.	https://chowdsp.com/products.html	https://github\.com/[^"/]+/[^"/]+/releases/download/[^"]+/ChowMultiTool-Mac[^"]*\.dmg	first
chowdsp-chowphaser	effect	ChowPhaser	chowdsp	auto		https://chowdsp.com/products.html	Phaser. Open source.	https://chowdsp.com/products.html	https://github\.com/[^"/]+/[^"/]+/releases/download/[^"]+/ChowPhaser-Mac[^"]*\.dmg	first
dawesome-sol	effect	Sol	Dawesome	auto		https://www.dawesomemusic.com/downloads/	Textural ambient reverb.	https://dawesome.ams3.cdn.digitaloceanspaces.com/hues/sol/Sol_1.02.pkg		first
dymai-sound-gluecomp-3b	effect	GLUECOMP-3B	DYMAI Sound	auto		https://plugins.dymai.org/gluecomp-3b	Three-band glue compressor, downward and upward per band.	https://plugins.dymai.org/gluecomp-3b	/gluecomp-3b/downloads/GLUECOMP-3B-[0-9.]+[a-z]?-macOS-Universal\.pkg	first
full-bucket-music-brigade-delay	effect	Brigade Delay	Full Bucket Music	auto		https://www.fullbucket.de/music/fbdelay.html	Simulates classic analog delays.	https://www.fullbucket.de/music/fbdelay.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-fbvc	effect	FBVC	Full Bucket Music	auto		https://www.fullbucket.de/music/fbvc.html	Simulates the Korg VC-10 vocoder (1978).	https://www.fullbucket.de/music/fbvc.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-frequency-shifter	effect	Frequency Shifter	Full Bucket Music	auto		https://www.fullbucket.de/music/freqshifter.html	Frequency shifter.	https://www.fullbucket.de/music/freqshifter.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-grain-strain	effect	Grain Strain	Full Bucket Music	auto		https://www.fullbucket.de/music/grainstrain.html	Granular effect.	https://www.fullbucket.de/music/grainstrain.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
full-bucket-music-phaser	effect	Phaser	Full Bucket Music	auto		https://www.fullbucket.de/music/fbphaser.html	Simulates classic analog phasers.	https://www.fullbucket.de/music/fbphaser.html	dl\.php\?file=[a-z0-9]+(_[0-9]+)+_mac"	first
hack-slash-follow	effect	Follow	Hack&Slash	manual		https://audio.hacknslash.app/follow/	Smooths the rhythm out of a sound into a slow swell, then an EQ and a granular reverb.			
illformed-glitch-2	effect	Glitch 2	Illformed	auto		https://illformed.com/glitch/	Sequenced glitch effects.	https://illformed.com/downloads/Glitch_2_1_5_Mac_Free.zip		first
joe-croskey-aurora	effect	Aurora	Joe Croskey	auto		https://joecroskey.com/Aurora	Meter and visualiser: waveform, spectrum, stereo, 3D. Audio passes through unchanged. Open source, preview.	https://joecroskey.com/Aurora	/aurora/downloads/Aurora-[0-9.]+-macOS-universal\.zip	first
kaizen-dsp-choroboros	effect	Choroboros	Kaizen DSP	auto		https://kaizendsp.com/download	Chorus. Two of its engines (Green and Purple) are free; the others need a paid licence.	https://kaizendsp.com/api/downloads/choroboros/macos		first
kilohearts-3-band-eq	effect	3-Band EQ	Kilohearts	manual	Needs account	https://kilohearts.com/products/3band_eq	3-band EQ.			
kilohearts-bitcrush	effect	Bitcrush	Kilohearts	manual	Needs account	https://kilohearts.com/products/bitcrush	Low sample rate and bit depth.			
kilohearts-channel-mixer	effect	Channel Mixer	Kilohearts	manual	Needs account	https://kilohearts.com/products/channel_mixer	Stereo and phase utility.			
kilohearts-chorus	effect	Chorus	Kilohearts	manual	Needs account	https://kilohearts.com/products/chorus	Chorus.			
kilohearts-clipper	effect	Clipper	Kilohearts	manual	Needs account	https://kilohearts.com/products/clipper	Peak trimming.			
kilohearts-comb-filter	effect	Comb Filter	Kilohearts	manual	Needs account	https://kilohearts.com/products/comb_filter	Cuts frequencies at intervals.			
kilohearts-compactor	effect	Compactor	Kilohearts	manual	Needs account	https://kilohearts.com/products/compactor	Sidechain ducking.			
kilohearts-compressor	effect	Compressor	Kilohearts	manual	Needs account	https://kilohearts.com/products/compressor	Compressor.			
kilohearts-delay	effect	Delay	Kilohearts	manual	Needs account	https://kilohearts.com/products/delay	Delay.			
kilohearts-distortion	effect	Distortion	Kilohearts	manual	Needs account	https://kilohearts.com/products/distortion	Distortion.			
kilohearts-dual-delay	effect	Dual Delay	Kilohearts	manual	Needs account	https://kilohearts.com/products/dual_delay	Crossfeeding echoes.			
kilohearts-dynamics	effect	Dynamics	Kilohearts	manual	Needs account	https://kilohearts.com/products/dynamics	Compression and expansion.			
kilohearts-ensemble	effect	Ensemble	Kilohearts	manual	Needs account	https://kilohearts.com/products/ensemble	Moving chorus.			
kilohearts-filter	effect	Filter	Kilohearts	manual	Needs account	https://kilohearts.com/products/filter	Common filter types.			
kilohearts-flanger	effect	Flanger	Kilohearts	manual	Needs account	https://kilohearts.com/products/flanger	Flanger.			
kilohearts-formant-filter	effect	Formant Filter	Kilohearts	manual	Needs account	https://kilohearts.com/products/formant_filter	Vocal coloring.			
kilohearts-frequency-shifter	effect	Frequency Shifter	Kilohearts	manual	Needs account	https://kilohearts.com/products/frequency_shifter	Frequency shifter.			
kilohearts-gain	effect	Gain	Kilohearts	manual	Needs account	https://kilohearts.com/products/gain	Volume control.			
kilohearts-gate	effect	Gate	Kilohearts	manual	Needs account	https://kilohearts.com/products/gate	Gate.			
kilohearts-haas	effect	Haas	Kilohearts	manual	Needs account	https://kilohearts.com/products/haas	Stereo widening.			
kilohearts-ladder-filter	effect	Ladder Filter	Kilohearts	manual	Needs account	https://kilohearts.com/products/ladder_filter	Ladder filter.			
kilohearts-limiter	effect	Limiter	Kilohearts	manual	Needs account	https://kilohearts.com/products/limiter	Limiter.			
kilohearts-nonlinear-filter	effect	Nonlinear Filter	Kilohearts	manual	Needs account	https://kilohearts.com/products/nonlinear_filter	Coloring filter.			
kilohearts-phase-distortion	effect	Phase Distortion	Kilohearts	manual	Needs account	https://kilohearts.com/products/phase_distortion	Phase modulation.			
kilohearts-phaser	effect	Phaser	Kilohearts	manual	Needs account	https://kilohearts.com/products/phaser	Phaser.			
kilohearts-pitch-shifter	effect	Pitch Shifter	Kilohearts	manual	Needs account	https://kilohearts.com/products/pitch_shifter	Pitch shifter.			
kilohearts-resonator	effect	Resonator	Kilohearts	manual	Needs account	https://kilohearts.com/products/resonator	Harmonic resonance.			
kilohearts-reverb	effect	Reverb	Kilohearts	manual	Needs account	https://kilohearts.com/products/reverb	Reverb.			
kilohearts-reverser	effect	Reverser	Kilohearts	manual	Needs account	https://kilohearts.com/products/reverser	Reversed echo.			
kilohearts-ring-mod	effect	Ring Mod	Kilohearts	manual	Needs account	https://kilohearts.com/products/ring_mod	Ring modulator.			
kilohearts-shaper	effect	Shaper	Kilohearts	manual	Needs account	https://kilohearts.com/products/shaper	Distortion with custom shapes.			
kilohearts-stereo	effect	Stereo	Kilohearts	manual	Needs account	https://kilohearts.com/products/stereo	Width and panning.			
kilohearts-tape-stop	effect	Tape Stop	Kilohearts	manual	Needs account	https://kilohearts.com/products/tape_stop	Tape speed simulation.			
kilohearts-trance-gate	effect	Trance Gate	Kilohearts	manual	Needs account	https://kilohearts.com/products/trance_gate	Sequenced gate.			
kilohearts-transient-shaper	effect	Transient Shaper	Kilohearts	manual	Needs account	https://kilohearts.com/products/transient_shaper	Attack shaping.			
kirin-kirin-hypha	effect	Kirin Hypha	Kirin	auto		https://github.com/heyalohaloha/kirin_hypha/releases	Meter pair (PRE before a chain, POST after it) that shows what the chain changed and compares at matched loudness. Open source.	https://api.github.com/repos/heyalohaloha/kirin_hypha/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/Kirin-Hypha-[0-9.]+-macOS-Universal\.pkg"	first
klanghelm-dc1a	effect	DC1A	Klanghelm	manual		https://klanghelm.com/contents/products/DC1A.html	Character compressor.			
klanghelm-ivgi	effect	IVGI	Klanghelm	manual		https://klanghelm.com/contents/products/IVGI.html	Saturation and distortion.			
klanghelm-mjuc-jr	effect	MJUC jr.	Klanghelm	manual		https://klanghelm.com/contents/products/MJUCjr.html	Variable-tube compressor.			
knightsnare-knight-33609	effect	Knight 33609	Knightsnare	manual		https://knightsnare.com/	Stereo limiter and compressor in console style.			
knightsnare-knight-duo	effect	Knight Duo	Knightsnare	manual		https://knightsnare.com/	Compressor, limiter and gate.			
knightsnare-knight-phase-74	effect	Knight Phase 74	Knightsnare	manual		https://knightsnare.com/	Dual opto phaser.			
knightsnare-knight-space-74	effect	Knight Space 74	Knightsnare	manual		https://knightsnare.com/	Dub echo and space machine.			
knightsnare-knightstress	effect	Knightstress	Knightsnare	manual		https://knightsnare.com/	Character compressor.			
knightsnare-knightverb-2000	effect	Knightverb 2000	Knightsnare	manual		https://knightsnare.com/	Early digital reverb.			
knightsnare-kns-q160	effect	KNS Q160	Knightsnare	manual		https://knightsnare.com/	Quad digital delay in the style of the 1980s.			
knightsnare-kns16	effect	KNS16	Knightsnare	manual		https://knightsnare.com/	1980s digital reverb.			
knightsnare-optical-knight	effect	Optical Knight	Knightsnare	manual		https://knightsnare.com/	Optical leveling compressor.			
knightsnare-parallelogram	effect	Parallelogram	Knightsnare	manual		https://knightsnare.com/	Granular texture processor.			
knightsnare-pluto-z	effect	Pluto Z	Knightsnare	manual		https://knightsnare.com/	Modular reverb and looper.			
m-media-audio-thunderbuss-instruments	effect	Thunderbuss Instruments	M Media Audio	manual		https://www.mmediaaudio.com/plugins/thunderbuss-instruments/	Bus processor for guitars and keys.			
onetakz-soundstage-au	effect	SoundStage AU	OneTakz	manual		https://www.onetakz.com/	Stereo field visualizer, 2D and 3D. Audio passes through unchanged.			
overload-audio-echodude-bbd-150	effect	ECHODUDE BBD-150	Overload Audio	manual		https://overloadaudio.gumroad.com/l/echodudebbd150	Bucket-brigade echo.			
parallax-audio-virtual-sound-stage	effect	Virtual Sound Stage	Parallax Audio	auto		https://www.parallax.audio/	Places instruments on a virtual stage: direct sound and early reflections. Free legacy edition of a former commercial plug-in.	https://api.github.com/repos/gabrielheinrich/vss-dist/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/VirtualSoundStage\.[0-9.]+\.pkg"	first
pulsar-modular-q-bit	effect	Q BIT	Pulsar Modular	manual		https://www.pulsarmodular.com/product/q-bit/	Bit crusher with a time hold that repeats slices in tempo. The free order gives its licence key.			
reasonable-audio-preamble	effect	Preamble	Reasonable Audio	manual	Needs account	https://reasonableaudio.com/preamble	Preamp and distortion.			
riverflux-audio-rf-16vu	effect	RF-16VU	Riverflux Audio	manual		https://riverfluxaudio.com/relic	VCA compressor and limiter. Part of Relic.			
riverflux-audio-rf-1b	effect	RF-1B	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Tube optical compressor. Part of Relic.			
riverflux-audio-rf-201	effect	RF-201	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Tape echo and spring reverb. Part of Relic.			
riverflux-audio-rf-224	effect	RF-224	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Digital reverb. Part of Relic.			
riverflux-audio-rf-2a	effect	RF-2A	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Optical compressor. Part of Relic.			
riverflux-audio-rf-480r	effect	RF-480R	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Studio reverb. Part of Relic.			
riverflux-audio-rf-55a	effect	RF-55A	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Three-band EQ. Part of Relic.			
riverflux-audio-rf-56	effect	RF-56	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Ten-band graphic EQ. Part of Relic.			
riverflux-audio-rf-67	effect	RF-67	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Stereo vari-mu limiter. Part of Relic.			
riverflux-audio-rf-73	effect	RF-73	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Preamp and EQ. Part of Relic.			
riverflux-audio-rf-76	effect	RF-76	Riverflux Audio	manual		https://riverfluxaudio.com/relic	FET limiting amplifier. Part of Relic.			
riverflux-audio-rf-a80	effect	RF-A80	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Multichannel tape machine. Part of Relic.			
riverflux-audio-rf-at12	effect	RF-AT12	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Mastering tape recorder. Part of Relic.			
riverflux-audio-rf-bus	effect	RF-BUS	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Stereo bus compressor. Part of Relic.			
riverflux-audio-rf-diss	effect	RF-DISS	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Compressor and distortion. Part of Relic.			
riverflux-audio-rf-e	effect	RF-E	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Console channel strip. Part of Relic.			
riverflux-audio-rf-eq1-a	effect	RF-EQ1-A	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Program equalizer. Part of Relic.			
riverflux-audio-rf-mq-5	effect	RF-MQ-5	Riverflux Audio	manual		https://riverfluxaudio.com/relic	Mid-range equalizer. Part of Relic.			
riverflux-audio-spatial-eq	effect	Spatial EQ	Riverflux Audio	manual		https://riverfluxaudio.gumroad.com/l/Spatial-EQ	Eight-band EQ; a Depth control per band moves that part of the sound back and to the sides.			
socalabs-abtester	effect	ABTester	SocaLabs	auto		https://socalabs.com/developer-tools/abtester/	Switches between A and B inputs for comparison.	https://socalabs.com/files/get.php?id=ABTester.pkg		first
socalabs-addinvert	effect	AddInvert	SocaLabs	auto		https://socalabs.com/developer-tools/addinvert/	Adds or inverts left and right channels.	https://socalabs.com/files/get.php?id=AddInvert.pkg		first
socalabs-bitcrusher	effect	BitCrusher	SocaLabs	auto		https://socalabs.com/effects/bitcrusher/	Bit crusher.	https://socalabs.com/files/get.php?id=BitCrusher.pkg		first
socalabs-channelmute	effect	ChannelMute	SocaLabs	auto		https://socalabs.com/developer-tools/channelmute/	Mutes left or right channel.	https://socalabs.com/files/get.php?id=ChannelMute.pkg		first
socalabs-compensateddelay	effect	CompensatedDelay	SocaLabs	auto		https://socalabs.com/developer-tools/compensateddelay/	Delay that reports itself to the host for compensation.	https://socalabs.com/files/get.php?id=CompensatedDelay.pkg		first
socalabs-compressor	effect	Compressor	SocaLabs	auto		https://socalabs.com/effects/compressor/	Mono or stereo compressor with soft knee.	https://socalabs.com/files/get.php?id=Compressor.pkg		first
socalabs-correlation	effect	Correlation	SocaLabs	auto		https://socalabs.com/analysis/correlation/	Stereo phase correlation and balance meter.	https://socalabs.com/files/get.php?id=Correlation.pkg		first
socalabs-crossfeed	effect	Crossfeed	SocaLabs	auto		https://socalabs.com/effects/crossfeed/	Crossfeed for headphones.	https://socalabs.com/files/get.php?id=Crossfeed.pkg		first
socalabs-delay	effect	Delay	SocaLabs	auto		https://socalabs.com/effects/delay/	Stereo delay with feedback and mix.	https://socalabs.com/files/get.php?id=Delay.pkg		first
socalabs-expander	effect	Expander	SocaLabs	auto		https://socalabs.com/effects/expander/	Mono or stereo expander.	https://socalabs.com/files/get.php?id=Expander.pkg		first
socalabs-gate	effect	Gate	SocaLabs	auto		https://socalabs.com/effects/gate/	Mono or stereo noise gate.	https://socalabs.com/files/get.php?id=Gate.pkg		first
socalabs-graphiceq	effect	GraphicEQ	SocaLabs	auto		https://socalabs.com/effects/graphiceq/	Graphic equalizer.	https://socalabs.com/files/get.php?id=GraphicEQ.pkg		first
socalabs-hugegain	effect	HugeGain	SocaLabs	auto		https://socalabs.com/developer-tools/hugegain/	Gain from -100 dB to +100 dB.	https://socalabs.com/files/get.php?id=HugeGain.pkg		first
socalabs-limiter	effect	Limiter	SocaLabs	auto		https://socalabs.com/effects/limiter/	Mono or stereo limiter.	https://socalabs.com/files/get.php?id=Limiter.pkg		first
socalabs-loudness	effect	Loudness	SocaLabs	auto		https://socalabs.com/analysis/loudness/	LUFS, true peak and RMS meter.	https://socalabs.com/files/get.php?id=Loudness.pkg		first
socalabs-maths	effect	Maths	SocaLabs	auto		https://socalabs.com/developer-tools/maths/	Mathematical operations on audio.	https://socalabs.com/files/get.php?id=Maths.pkg		first
socalabs-mverb2020	effect	Mverb2020	SocaLabs	auto		https://socalabs.com/effects/mverb2020/	Plate reverb based on the work of Martin Eastwood.	https://socalabs.com/files/get.php?id=Mverb2020.pkg		first
socalabs-oscilloscope	effect	Oscilloscope	SocaLabs	auto		https://socalabs.com/analysis/oscilloscope/	Stereo oscilloscope.	https://socalabs.com/files/get.php?id=Oscilloscope.pkg		first
socalabs-pitchtrack	effect	PitchTrack	SocaLabs	auto		https://socalabs.com/analysis/pitchtrack/	Shows detected pitch and cents offset.	https://socalabs.com/files/get.php?id=PitchTrack.pkg		first
socalabs-sampledelay	effect	SampleDelay	SocaLabs	auto		https://socalabs.com/effects/sampledelay/	Delays audio by a number of samples.	https://socalabs.com/files/get.php?id=SampleDelay.pkg		first
socalabs-simpleverb	effect	SimpleVerb	SocaLabs	auto		https://socalabs.com/effects/simpleverb/	CPU-efficient reverb.	https://socalabs.com/files/get.php?id=SimpleVerb.pkg		first
socalabs-spectrumanalyzer	effect	SpectrumAnalyzer	SocaLabs	auto		https://socalabs.com/analysis/spectrumanalyzer/	Spectrum analyzer.	https://socalabs.com/files/get.php?id=SpectrumAnalyzer.pkg		first
socalabs-stereoenhancer	effect	StereoEnhancer	SocaLabs	auto		https://socalabs.com/effects/stereoenhancer/	Widens or narrows the stereo image.	https://socalabs.com/files/get.php?id=StereoEnhancer.pkg		first
socalabs-stereoprocessor	effect	StereoProcessor	SocaLabs	auto		https://socalabs.com/effects/stereoprocessor/	Mid/side encoding and decoding.	https://socalabs.com/files/get.php?id=StereoProcessor.pkg		first
socalabs-vu	effect	VU	SocaLabs	auto		https://socalabs.com/analysis/vu/	Pair of analogue-style VU meters.	https://socalabs.com/files/get.php?id=VU.pkg		first
socalabs-xyscope	effect	XYScope	SocaLabs	auto		https://socalabs.com/analysis/xyscope/	XY oscilloscope for stereo signals.	https://socalabs.com/files/get.php?id=XYScope.pkg		first
sonosaurus-paulxstretch	effect	PaulXStretch	Sonosaurus	auto		https://sonosaurus.com/paulxstretch/	Extreme time stretching. Open source.	https://sonosaurus.com/paulxstretch/	releases/paulxstretch-[0-9.]+-mac\.dmg	first
steven-atkinson-neural-amp-modeler	effect	Neural Amp Modeler	Steven Atkinson	auto		https://www.neuralampmodeler.com/	Plays deep-learning models of guitar amps and pedals. Open source.	https://api.github.com/repos/sdatkinson/NeuralAmpModelerPlugin/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/NeuralAmpModeler-v[0-9.]+-mac\.dmg"	first
surge-synth-team-surge-xt-effects	effect	Surge XT Effects	Surge Synth Team	auto		https://surge-synthesizer.github.io/downloads/	The Surge XT effects as a plug-in. Installed with Surge XT. Open source.	https://api.github.com/repos/surge-synthesizer/releases-xt/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/surge-xt-macOS-[0-9.]+\.dmg"	first
tal-software-tal-bitcrusher	effect	TAL-Bitcrusher	TAL Software	auto		https://tal-software.com/products/tal-bitcrusher	Bit crusher.	https://tal-software.com/products/tal-bitcrusher	[^"]*/downloads/plugins/TAL-Bitcrusher-installer_macos\.zip	first
tal-software-tal-chorus-lx	effect	TAL-Chorus-LX	TAL Software	auto		https://tal-software.com/products/tal-chorus-lx	Chorus.	https://tal-software.com/products/tal-chorus-lx	[^"]*/downloads/plugins/TAL-Chorus-LX-installer_macos\.zip	first
tal-software-tal-filter-2	effect	TAL-Filter-2	TAL Software	auto		https://tal-software.com/products/tal-filter	Filter.	https://tal-software.com/products/tal-filter	[^"]*/downloads/plugins/TAL-Filter-2-installer_macos\.zip	first
tal-software-tal-reverb-3	effect	TAL-Reverb-3	TAL Software	auto		https://tal-software.com/products/tal-reverb	Reverb.	https://tal-software.com/products/tal-reverb	[^"]*/downloads/plugins/TAL-Reverb-3-installer(_macos)?\.(pkg|zip)	first
tal-software-tal-reverb-4	effect	TAL-Reverb-4	TAL Software	auto		https://tal-software.com/products/tal-reverb-4	Reverb.	https://tal-software.com/products/tal-reverb-4	[^"]*/downloads/plugins/TAL-Reverb-4-installer(_macos)?\.(pkg|zip)	first
tal-software-tal-vocoder-2	effect	TAL-Vocoder-2	TAL Software	auto		https://tal-software.com/products/tal-vocoder	Vocoder.	https://tal-software.com/products/tal-vocoder	[^"]*/downloads/plugins/TAL-Vocoder-2-installer_macos\.zip	first
techivation-t-de-esser-2	effect	T-De-Esser 2	Techivation	auto		https://techivation.com/t-de-esser/	De-esser.	https://techivation.com/t-de-esser/	https://static\.techivation\.com/uploads/T-De-Esser%202%20Installers%20v[0-9.]+\.zip	first
techivation-tilt-eq	effect	Tilt EQ	Techivation	auto		https://techivation.com/tilt-eq/	Tilt equalizer.	https://static.techivation.com/uploads/Techivation%20Tilt%20EQ%20v1.0.0.zip		first
techivation-t-saturator	effect	T-Saturator	Techivation	manual	Needs account	https://techivation.com/t-saturator/	Level-independent saturation: spectral clipper, tube, tape and fold.			
tokyo-dawn-labs-tdr-kotelnikov	effect	TDR Kotelnikov	Tokyo Dawn Labs	auto		https://www.tokyodawn.net/tdr-kotelnikov/	Wideband compressor for stereo bus work.	https://www.tokyodawn.net/tdr-kotelnikov/	https://www\.tokyodawn\.net/labs/[A-Za-z]+/[0-9.]+/TDR Kotelnikov\.zip	first
tokyo-dawn-labs-tdr-molotok	effect	TDR Molotok	Tokyo Dawn Labs	auto		https://www.tokyodawn.net/tdr-molotok/	Compressor with a range of colours.	https://www.tokyodawn.net/tdr-molotok/	https://www\.tokyodawn\.net/labs/[A-Za-z]+/[0-9.]+/TDR Molotok\.zip	first
tokyo-dawn-labs-tdr-nova	effect	TDR Nova	Tokyo Dawn Labs	auto		https://www.tokyodawn.net/tdr-nova/	Dynamic equalizer.	https://www.tokyodawn.net/tdr-nova/	https://www\.tokyodawn\.net/labs/[A-Za-z]+/[0-9.]+/TDR Nova\.zip	first
tokyo-dawn-labs-tdr-prism	effect	TDR Prism	Tokyo Dawn Labs	auto		https://www.tokyodawn.net/tdr-prism/	Spectrum analyzer.	https://www.tokyodawn.net/tdr-prism/	https://www\.tokyodawn\.net/labs/[A-Za-z]+/[0-9.]+/TDR Prism\.zip	first
tokyo-dawn-labs-tdr-vos-slickeq	effect	TDR VOS SlickEQ	Tokyo Dawn Labs	auto		https://www.tokyodawn.net/tdr-vos-slickeq/	Mixing and mastering equalizer.	https://www.tokyodawn.net/tdr-vos-slickeq/	https://www\.tokyodawn\.net/labs/[A-Za-z]+/[0-9.]+/TDR VOS SlickEQ\.zip	first
u-he-protoverb	effect	Protoverb	u-he	auto		https://u-he.com/products/protoverb/	Experimental research reverb.	https://u-he.com/products/protoverb/	https://dl\.u-he\.com/releases/Protoverb_[^"]*_Mac\.zip	first
valhalla-dsp-valhalla-freqecho	effect	Valhalla FreqEcho	Valhalla DSP	manual		https://valhalladsp.com/shop/delay/valhalla-freq-echo/	Frequency shifter plus analog echo.			
valhalla-dsp-valhalla-spacemodulator	effect	Valhalla SpaceModulator	Valhalla DSP	manual		https://valhalladsp.com/shop/modulation/valhalla-space-modulator/	Flanger, eleven algorithms.			
valhalla-dsp-valhalla-supermassive	effect	Valhalla Supermassive	Valhalla DSP	manual		https://valhalladsp.com/shop/reverb/valhalla-supermassive/	Massive reverbs and delays, 22 modes.			
voxengo-anspec	effect	AnSpec	Voxengo	auto		https://www.voxengo.com/product/anspec/	Analog-style spectrum analyzer.	https://www.voxengo.com/product/anspec/	https://www\.voxengo\.com/files/VoxengoAnSpec_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-beeper	effect	Beeper	Voxengo	auto		https://www.voxengo.com/product/beeper/	Inserts beeps, noise bursts or silence.	https://www.voxengo.com/product/beeper/	https://www\.voxengo\.com/files/VoxengoBeeper_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-boogex	effect	Boogex	Voxengo	auto		https://www.voxengo.com/product/boogex/	Guitar amp with cabinet modeling, gate and reverb.	https://www.voxengo.com/product/boogex/	https://www\.voxengo\.com/files/VoxengoBoogex_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-correlometer	effect	Correlometer	Voxengo	auto		https://www.voxengo.com/product/correlometer/	Multi-band correlation meter.	https://www.voxengo.com/product/correlometer/	https://www\.voxengo\.com/files/VoxengoCorrelometer_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-latency-delay	effect	Latency Delay	Voxengo	auto		https://www.voxengo.com/product/latencydelay/	Compensates latency that other plug-ins do not report.	https://www.voxengo.com/product/latencydelay/	https://www\.voxengo\.com/files/VoxengoLatencyDelay_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-marvel-geq	effect	Marvel GEQ	Voxengo	auto		https://www.voxengo.com/product/marvelgeq/	Linear-phase 16-band graphic equalizer.	https://www.voxengo.com/product/marvelgeq/	https://www\.voxengo\.com/files/VoxengoMarvelGEQ_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-msed	effect	MSED	Voxengo	auto		https://www.voxengo.com/product/msed/	Mid/side encoder and decoder.	https://www.voxengo.com/product/msed/	https://www\.voxengo\.com/files/VoxengoMSED_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-oldskoolverb	effect	OldSkoolVerb	Voxengo	auto		https://www.voxengo.com/product/oldskoolverb/	Classic stereo reverb, plate to hall.	https://www.voxengo.com/product/oldskoolverb/	https://www\.voxengo\.com/files/VoxengoOldSkoolVerb_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-overtone-geq	effect	Overtone GEQ	Voxengo	auto		https://www.voxengo.com/product/overtonegeq/	7-band harmonic graphic equalizer.	https://www.voxengo.com/product/overtonegeq/	https://www\.voxengo\.com/files/VoxengoOvertoneGEQ_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-sound-delay	effect	Sound Delay	Voxengo	auto		https://www.voxengo.com/product/sounddelay/	Delay set in milliseconds and samples.	https://www.voxengo.com/product/sounddelay/	https://www\.voxengo\.com/files/VoxengoSoundDelay_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-span	effect	SPAN	Voxengo	auto		https://www.voxengo.com/product/span/	FFT spectrum analyzer.	https://www.voxengo.com/product/span/	https://www\.voxengo\.com/files/VoxengoSPAN_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-stereo-touch	effect	Stereo Touch	Voxengo	auto		https://www.voxengo.com/product/stereotouch/	Stereo widening for mono tracks.	https://www.voxengo.com/product/stereotouch/	https://www\.voxengo\.com/files/VoxengoStereoTouch_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-tempo-delay	effect	Tempo Delay	Voxengo	auto		https://www.voxengo.com/product/tempodelay/	Tempo-based delay with filter and tremolo.	https://www.voxengo.com/product/tempodelay/	https://www\.voxengo\.com/files/VoxengoTempoDelay_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
voxengo-teq-421	effect	TEQ-421	Voxengo	auto		https://www.voxengo.com/product/teq421/	Triple equalizer.	https://www.voxengo.com/product/teq421/	https://www\.voxengo\.com/files/VoxengoTEQ421_[0-9]+_Mac_AU_AAX_VST_setup\.dmg	first
wave-arts-tube-saturator-vintage	effect	Tube Saturator Vintage	Wave Arts	manual		https://wavearts.com/products/plugins/tube-saturator-vintage/	Tube preamp emulation. Needs a free serial, sent by email.			
wavesfactory-cassette-transport	effect	Cassette Transport	Wavesfactory	manual		https://www.wavesfactory.com/free-vst-plugins/	Tape speeding up and slowing down, with the noise of a cassette deck's buttons and motor.			
wavesfactory-flash	effect	Flash	Wavesfactory	manual		https://www.wavesfactory.com/free-vst-plugins/	Transient shaper with mid/side and a clipper.			
wavesfactory-sk10	effect	SK10	Wavesfactory	manual		https://www.wavesfactory.com/free-vst-plugins/	Simulates a sub-kick microphone.			
wavesfactory-snarebuzz	effect	SnareBuzz	Wavesfactory	manual		https://www.wavesfactory.com/free-vst-plugins/	Simulates the sympathetic buzz of snare wires.			
wildergarden-maim	effect	Maim	Wildergarden	auto		https://github.com/ArdenButterfield/Maim/releases	Distortion that bends real MP3 and Opus encoders. Open source.	https://api.github.com/repos/ArdenButterfield/Maim/releases?per_page=100	https://github\.com/[^"]+/releases/download/[^"]+/Maim-[0-9.]+-macOS\.dmg"	first
woodstock-audio-waveform-compressor	effect	Waveform Compressor	Woodstock Audio	manual		https://woodstockaudio.com/product/waveform-compressor	Compressor with VCA and optical modes and a before/after waveform display.			
xfer-records-dimension-expander	effect	Dimension Expander	Xfer Records	auto		https://xferrecords.com/freeware	Stereo widener.	https://xferrecords.com/freeware	/product_downloads/32/freeware	first
xfer-records-djmfilter	effect	DJMFilter	Xfer Records	auto		https://xferrecords.com/freeware	DJ mixer filter with drive and resonance.	https://xferrecords.com/freeware	/product_downloads/68/freeware	first
xfer-records-ott	effect	OTT	Xfer Records	auto		https://xferrecords.com/freeware	Multiband upward and downward compressor.	https://xferrecords.com/freeware	/product_downloads/[0-9]+/freeware	first
yoad-nevo-ready2mix-studio-reverb	effect	Ready2Mix Studio Reverb	Yoad Nevo	manual		https://www.yoadnevo.com/ready2mix	Studio reverb.			
youlean-youlean-loudness-meter-2	effect	Youlean Loudness Meter 2	Youlean	auto		https://youlean.co/youlean-loudness-meter/	Loudness meter: LUFS, LRA, PLR.	https://youlean.co/download-youlean-loudness-meter/	https://cdn\.youlean\.co/[^"]*macOS\.zip	first
zero9-signal-switch	effect	Signal Switch	ZERO9	manual		https://zero9.uk/plugins/signal-switch	Mono, polarity and level-matched checks. The download installs the whole ZERO9 suite; only Signal Switch is free.			
PROWAVE_CATALOG_END
}

KIND="$DEFAULT_KIND"; ONLY="$DEFAULT_ONLY"; LIST=0; DRY=0; GUI=0; YES=0; RESOLVE=0; ALLOW_UNVERIFIED=0
UNPACK_SEQ=0
while [ $# -gt 0 ]; do
  case "$1" in
    --list) LIST=1 ;;
    --dry-run) DRY=1 ;;
    --gui) GUI=1; YES=1 ;;
    --yes) YES=1 ;;
    --resolve) RESOLVE=1; YES=1 ;;
    --allow-unverified) ALLOW_UNVERIFIED=1 ;;
    --kind) shift; KIND="${1:-}" ;;
    --only) shift; ONLY="${1:-}"; KIND="" ;;
    -h|--help) sed -n '2,29p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

if [ "$LIST" = 1 ]; then
  catalog | cut -f1-8
  exit 0
fi

if [ "$RESOLVE" != 1 ] && [ "$(uname -s)" != "Darwin" ]; then echo "macOS only" >&2; exit 2; fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/prowave-free.XXXXXXXX")" || exit 2
chmod 700 "$WORK"
MOUNTS="$WORK/mounts.txt"; : > "$MOUNTS"
ROOTSH="$WORK/root.sh"; ROOTLOG="$WORK/root.log"; DONE="$WORK/done.txt"
: > "$DONE"; : > "$ROOTLOG"
squote() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
printf '#!/bin/sh\n' > "$ROOTSH"
# fix NAME: after an installer, clear quarantine on the plug-in bundle NAME it put in the
# plug-in folders and, when the maker did not sign it, sign it for this Mac (Apple Silicon
# refuses unsigned code). Runs as root; a bundle in the user's folder keeps its owner.
cat >> "$ROOTSH" <<ROOTFIX
fix() {
  for d in /Library/Audio/Plug-Ins/Components /Library/Audio/Plug-Ins/VST3 $(squote "$HOME/Library/Audio/Plug-Ins/Components") $(squote "$HOME/Library/Audio/Plug-Ins/VST3"); do
    f="\$d/\$1"
    [ -d "\$f" ] || continue
    u="\$(stat -f %u:%g "\$f")"
    echo "WARNING: removing com.apple.quarantine from \$f"
    xattr -dr com.apple.quarantine "\$f" 2>/dev/null
    if ! codesign --verify --deep "\$f" >/dev/null 2>&1; then
      echo "WARNING: applying ad-hoc codesign (-s -) to unsigned bundle \$f"
      codesign --force --deep -s - "\$f" >/dev/null 2>&1 && echo "signed \$f for this Mac"
    fi
    chown -R "\$u" "\$f" 2>/dev/null
  done
}
ROOTFIX
PKGIDS="$WORK/pkgids.txt"; : > "$PKGIDS"
# record ID TYPE VALUE: notes what was installed for the uninstaller. TYPE is pkg (an installer's
# package id, its receipt lists the files), name (a plug-in bundle in that installer), file (a
# plug-in copied here) or bid (bundle name/bundle id, to tell it from another maker's of that name). A dry run records nothing unless PROWAVE_MANIFEST names a file.
MANIFEST="${PROWAVE_MANIFEST:-$HOME/Library/Application Support/prowave-free-plugins/installed.tsv}"
record() {
  if [ "$DRY" = 1 ] && [ -z "$PROWAVE_MANIFEST" ]; then return 0; fi
  mkdir -p "$(dirname "$MANIFEST")" 2>/dev/null && printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "$MANIFEST"
}
N_OK=0; N_FAIL=0; N_MANUAL=0

cleanup() {
  if [ -s "$MOUNTS" ]; then
    while IFS= read -r mp; do hdiutil detach "$mp" -force >/dev/null 2>&1; done < "$MOUNTS"
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT
trap 'echo "@@ done ok=$N_OK fail=$N_FAIL manual=$N_MANUAL"; exit 130' INT TERM

say() { printf '%s\n' "$*"; }
ok() { N_OK=$((N_OK+1)); say "@@ ok $1"; }
fail() { N_FAIL=$((N_FAIL+1)); say "@@ fail $1 $2"; }
manual() { N_MANUAL=$((N_MANUAL+1)); say "@@ manual $1 $2"; }

fetch_page() {
  # PROWAVE_GITHUB_TOKEN (the server's job only) lifts GitHub's 60 lookups an hour
  case "$1" in
    https://api.github.com/*) if [ -n "$PROWAVE_GITHUB_TOKEN" ]; then
      curl -fsSL --compressed --max-time 60 --retry 2 -A "$UA" -H "Authorization: Bearer $PROWAVE_GITHUB_TOKEN" -w '\n@@EFFECTIVE %{url_effective}\n' "$1" 2>/dev/null; return; fi ;;
  esac
  curl -fsSL --compressed --max-time 60 --retry 2 -A "$UA" -w '\n@@EFFECTIVE %{url_effective}\n' "$1" 2>/dev/null
}

# links.tsv: id, https_url, unix time found, optional pinned sha256 (64 hex chars).
# Read once; a row counts when under 48 hours old and uses https://.
LINKS_URL="${PROWAVE_LINKS:-off}"
SHA_MANIFEST="${PROWAVE_SHA256_MANIFEST:-}"
is_https() {
  case "$1" in
    https://*) return 0 ;;
    *) return 1 ;;
  esac
}
load_links() {
  : > "$WORK/links.tsv"
  [ "$LINKS_URL" = off ] && return 0
  if ! is_https "$LINKS_URL"; then
    say "WARNING: ignoring non-HTTPS PROWAVE_LINKS URL: $LINKS_URL" >&2
    return 0
  fi
  if curl -fsS --max-time 15 -A "$UA" "$LINKS_URL" -o "$WORK/links.tsv.new" 2>/dev/null; then
    awk -F"$TAB" -v now="$(date +%s)" 'NF >= 3 && $2 ~ /^https:\/\// && $3 ~ /^[0-9]+$/ && now - $3 < 172800 && now - $3 > -3600' "$WORK/links.tsv.new" > "$WORK/links.tsv"
  fi
  rm -f "$WORK/links.tsv.new"
}
cached_url() { awk -F"$TAB" -v i="$1" '$1 == i {print $2; exit}' "$WORK/links.tsv"; }
cached_sha256() {
  h="$(awk -F"$TAB" -v i="$1" '$1 == i && NF >= 4 {print tolower($4); exit}' "$WORK/links.tsv")"
  if [ -z "$h" ] && [ -n "$SHA_MANIFEST" ] && [ -f "$SHA_MANIFEST" ]; then
    h="$(awk -F"$TAB" -v i="$1" '$1 == i && NF >= 2 {print tolower($2); exit}' "$SHA_MANIFEST")"
  fi
  case "$h" in
    [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f])
      printf '%s' "$h" ;;
    *) printf '' ;;
  esac
}
verify_sha256() {
  v_id="$1"; v_file="$2"
  expected="$(cached_sha256 "$v_id")"
  if [ -z "$expected" ]; then
    if [ "$ALLOW_UNVERIFIED" = 1 ]; then
      say "  WARNING: no pinned SHA-256 for $v_id; continuing because --allow-unverified was set" >&2
      return 0
    fi
    rm -f "$v_file"
    fail "$v_id" "missing pinned SHA-256 hash (refusing unverified download)"
    return 1
  fi
  if ! command -v shasum >/dev/null 2>&1; then
    rm -f "$v_file"
    fail "$v_id" "shasum tool not available to verify SHA-256"
    return 1
  fi
  actual="$(shasum -a 256 "$v_file" | awk '{print tolower($1)}')"
  if [ "$actual" != "$expected" ]; then
    rm -f "$v_file"
    fail "$v_id" "SHA-256 mismatch (expected $expected, got $actual)"
    return 1
  fi
  say "  SHA-256 verified ($actual)"
  return 0
}

# resolve LINK against BASE (the page's final address); HTTPS only
resolve() {
  link="$1"; base="$2"
  link="$(printf '%s' "$link" | sed -e 's/&amp;/\&/g' -e 's/ /%20/g')"
  case "$link" in
    https://*) printf '%s' "$link" ;;
    http://*) return 1 ;;
    //*) printf 'https:%s' "$link" ;;
    /*)
      origin="$(printf '%s' "$base" | sed -E 's#^(https://[^/]+).*#\1#')"
      is_https "$origin" || return 1
      printf '%s%s' "$origin" "$link" ;;
    *)
      dir="$(printf '%s' "$base" | sed -E 's#[?\#].*$##; s#/[^/]*$##')"
      is_https "$dir" || return 1
      printf '%s/%s' "$dir" "$link" ;;
  esac
}

# find_url SOURCE PATTERN PICK -> prints the file address
find_url() {
  src="$1"; pat="$2"; pick="$3"
  if [ -z "$pat" ]; then printf '%s' "$src"; return 0; fi
  case "$src" in
    https://api.github.com/repos/*/releases\?per_page=*)
      # GitHub releases come a page at a time, newest first: read on until the asset turns up
      n=1
      while [ "$n" -le 10 ]; do
        page="$(fetch_page "$src&page=$n")" || return 1
        hit="$(printf '%s\n' "$page" | grep -oE -- "$pat" | head -1 | sed -e 's/["'"'"']$//')"
        if [ -n "$hit" ]; then printf '%s' "$hit"; return 0; fi
        printf '%s\n' "$page" | grep -q '"browser_download_url"' || return 1
        n=$((n+1))
      done
      return 1 ;;
  esac
  page="$(fetch_page "$src")" || return 1
  base="$(printf '%s\n' "$page" | sed -n 's/^@@EFFECTIVE //p' | tail -1)"
  [ -n "$base" ] || base="$src"
  if [ "$pick" = "last" ]; then
    hit="$(printf '%s\n' "$page" | grep -oE -- "$pat" | tail -1)"
  else
    hit="$(printf '%s\n' "$page" | grep -oE -- "$pat" | head -1)"
  fi
  hit="$(printf '%s' "$hit" | sed -e 's/["'"'"']$//')"
  [ -n "$hit" ] || return 1
  resolve "$hit" "$base"
}

is_mac_bundle() { [ -d "$1/Contents/MacOS" ]; }

# scan DIR ID DEPTH: fills $WORK/$ID.pkgs and $WORK/$ID.bundles
scan() {
  dir="$1"; id="$2"; depth="$3"
  # installers, not inside a plug-in or app bundle
  find "$dir" \( -name '*.component' -o -name '*.vst3' -o -name '*.vst' -o -name '*.app' -o -name '*.clap' -o -name '*.aaxplugin' -o -name '__MACOSX' \) -prune -o \
       \( -iname '*.pkg' -o -iname '*.mpkg' \) -print 2>/dev/null |
    grep -viE '(aax|clap|uninstall|legacy)[^/]*$|[^a-zA-Z](win|windows|win32|win64|linux)([^a-zA-Z][^/]*)?$' >> "$WORK/$id.pkgs"
  if [ ! -s "$WORK/$id.pkgs" ]; then
    find "$dir" -name '__MACOSX' -prune -o \( -name '*.component' -o -name '*.vst3' \) -print -prune 2>/dev/null |
    while IFS= read -r b; do is_mac_bundle "$b" && printf '%s\n' "$b"; done >> "$WORK/$id.bundles"
  fi
  if [ ! -s "$WORK/$id.pkgs" ] && [ ! -s "$WORK/$id.bundles" ] && [ "$depth" -lt 3 ]; then
    find "$dir" \( -name '*.app' -o -name '__MACOSX' \) -prune -o \( -iname '*.zip' -o -iname '*.dmg' \) -print 2>/dev/null |
    grep -viE '[^a-zA-Z](win|windows|win32|win64|linux)([^a-zA-Z][^/]*)?$' > "$WORK/$id.nested.$depth"
    while IFS= read -r inner; do
      unpack "$inner" "$id" $((depth+1))
    done < "$WORK/$id.nested.$depth"
  fi
}

# unpack FILE ID DEPTH
unpack() {
  f="$1"; id="$2"; depth="$3"
  magic="$(head -c 4 "$f" 2>/dev/null)"
  UNPACK_SEQ=$((UNPACK_SEQ + 1))
  out="$WORK/$id.x$depth.$$.$UNPACK_SEQ"
  case "$magic" in
    xar!) printf '%s\n' "$f" >> "$WORK/$id.pkgs" ;;
    PK*)  mkdir -p "$out" && ditto -x -k "$f" "$out" 2>/dev/null && scan "$out" "$id" "$depth" ;;
    *)
      mp="$WORK/$id.mnt$depth.$UNPACK_SEQ"; mkdir -p "$mp"
      if [ "$GUI" = 1 ] || ( [ ! -t 0 ] && [ ! -r /dev/tty ] ); then
        say "  cannot attach $(basename "$f"): interactive confirmation is required for disk image license prompts"
        rmdir "$mp" 2>/dev/null
        return 1
      fi
      say "  mounting $(basename "$f") interactively (user confirmation required for any license prompt)..."
      if hdiutil attach "$f" -nobrowse -readonly -noautoopen -mountpoint "$mp" < /dev/tty; then
        printf '%s\n' "$mp" >> "$MOUNTS"
        mkdir -p "$out"
        # copy out so the image can be released straight away
        ditto "$mp" "$out" 2>/dev/null
        hdiutil detach "$mp" -force >/dev/null 2>&1
        scan "$out" "$id" "$depth"
      else
        rmdir "$mp" 2>/dev/null
        return 1
      fi ;;
  esac
}

copy_bundle() {
  b="$1"
  case "$b" in
    *.component) dest="$HOME/Library/Audio/Plug-Ins/Components" ;;
    *.vst3) dest="$HOME/Library/Audio/Plug-Ins/VST3" ;;
    *) return 0 ;;
  esac
  name="$(basename "$b")"
  printf '%s\n' "$dest/$name" >> "$WORK/$id.files"
  bidv="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$b/Contents/Info.plist" 2>/dev/null)"
  [ -n "$bidv" ] && record "$id" bid "$name/$bidv"
  if [ "$DRY" = 1 ]; then say "  would copy $name to ${dest#$HOME/}"; record "$id" file "$dest/$name"; return 0; fi
  mkdir -p "$dest" || return 1
  rm -rf "$dest/$name.prowave-new"
  ditto "$b" "$dest/$name.prowave-new" || return 1
  rm -rf "$dest/$name" && mv "$dest/$name.prowave-new" "$dest/$name" || return 1
  say "  WARNING: removing com.apple.quarantine from $dest/$name"
  xattr -dr com.apple.quarantine "$dest/$name" 2>/dev/null
  # Apple Silicon refuses unsigned code: sign for this Mac only when the maker did not
  if ! codesign --verify --deep "$dest/$name" >/dev/null 2>&1; then
    say "  WARNING: applying ad-hoc codesign (-s -) to unsigned bundle $dest/$name"
    codesign --force --deep -s - "$dest/$name" >/dev/null 2>&1
  fi
  record "$id" file "$dest/$name"
  say "  copied $name to ${dest#$HOME/}"
}

# ---- choose rows ----
ROWS="$WORK/rows.tsv"
if [ -n "$ONLY" ]; then
  catalog | awk -F"$TAB" -v only=",$ONLY," 'index(only, "," $1 ",")' > "$ROWS"
elif [ -n "$KIND" ] && [ "$KIND" != "all" ]; then
  catalog | awk -F"$TAB" -v k="$KIND" '$2 == k' > "$ROWS"
else
  catalog > "$ROWS"
fi
TOTAL="$(grep -c . "$ROWS")"
if [ "$TOTAL" = 0 ]; then echo "nothing selected" >&2; exit 2; fi

if [ "$YES" != 1 ]; then
  AUTO="$(awk -F"$TAB" '$5 == "auto"' "$ROWS" | grep -c .)"
  say "Pro Wave free plug-ins"
  say "  $AUTO to download from their makers and install"
  say "  $((TOTAL-AUTO)) to get by hand (listed at the end)"
  [ "$DRY" = 1 ] && say "  dry run: nothing will be installed"
  printf 'Press Return to start, Control-C to stop. '
  read -r _ < /dev/tty || exit 1
fi

load_links

# ---- --resolve: print the download addresses and stop ----
if [ "$RESOLVE" = 1 ]; then
  awk -F"$TAB" '$5 == "auto"' "$ROWS" | tr '\t' '\037' > "$ROWS.us"
  US="$(printf '\037')"
  while IFS="$US" read -r id kind name maker mode tag page desc src pat pick; do
    url="$(cached_url "$id")"; from=links
    when="$(awk -F"$TAB" -v i="$id" '$1 == i {print $3; exit}' "$WORK/links.tsv")"
    [ -n "$url" ] || { url="$(find_url "$src" "$pat" "$pick")"; from=live; when="$(date +%s)"; }
    if [ -n "$url" ]; then printf '%s\t%s\t%s\t%s\n' "$id" "$url" "$when" "$from"
    else printf '%s\tnot found\n' "$id" >&2; fi
  done < "$ROWS.us"
  exit 0
fi

# ---- phase 1: download and unpack, as the user ----
SEEN="$WORK/seen.tsv"; : > "$SEEN"
US="$(printf '\037')"
tr '\t' '\037' < "$ROWS" > "$ROWS.us"
while IFS="$US" read -r id kind name maker mode tag page desc src pat pick; do
  [ -n "$id" ] || continue
  say "@@ start $id"
  if [ "$mode" != "auto" ]; then manual "$id" "$page"; continue; fi
  say "$name ($maker)"
  url="$(cached_url "$id")"
  [ -n "$url" ] || url="$(find_url "$src" "$pat" "$pick")"
  if [ -z "$url" ]; then fail "$id" "download link not found, get it from $page"; continue; fi
  if ! is_https "$url"; then fail "$id" "refusing non-HTTPS download URL: $url"; continue; fi
  prev="$(awk -F"$TAB" -v u="$url" '$1 == u {print $2; exit}' "$SEEN")"
  if [ -n "$prev" ]; then
    # same installer as an earlier row (one installer, several plug-ins)
    if grep -q "^$prev\$" "$PKGIDS"; then printf '%s %s\n' "$prev" "$id" >> "$WORK/alias.txt"
    elif grep -q "^$prev\$" "$DONE"; then
      [ -s "$WORK/$prev.files" ] && while IFS= read -r f; do record "$id" file "$f"; done < "$WORK/$prev.files"
      ok "$id"
    else fail "$id" "its installer failed earlier in this run"; fi
    continue
  fi
  printf '%s\t%s\n' "$url" "$id" >> "$SEEN"
  file="$WORK/$id.download"
  say "  $url"
  if ! curl -fL --proto '=https' --proto-redir '=https' --max-time 1800 --retry 2 -sS -A "$UA" -e "$page" -o "$file" "$url" 2>"$WORK/$id.err"; then
    rm -f "$file"
    fail "$id" "download failed: $(tail -1 "$WORK/$id.err" | cut -c1-120)"; continue
  fi
  if ! verify_sha256 "$id" "$file"; then
    continue
  fi
  : > "$WORK/$id.pkgs"; : > "$WORK/$id.bundles"
  unpack "$file" "$id" 0
  if [ -s "$WORK/$id.pkgs" ]; then
    printf '%s\n' "$id" >> "$PKGIDS"
    printf 'r=0\n' >> "$ROOTSH"
    while IFS= read -r p; do
      say "  installer: $(basename "$p")"
      printf 'installer -pkg %s -target / >/dev/null 2>&1 || r=1\n' "$(squote "$p")" >> "$ROOTSH"
      # the plug-in bundles this installer holds, for fix after it runs
      UNPACK_SEQ=$((UNPACK_SEQ + 1))
      ex="$WORK/$id.expand.$UNPACK_SEQ"
      if pkgutil --expand "$p" "$ex" >/dev/null 2>&1; then
        find "$ex" -name Bom -exec lsbom -s {} \; 2>/dev/null > "$WORK/$id.bom"
        grep -oE '[^/]+\.(component|vst3)(/|$)' "$WORK/$id.bom" | sed 's#/$##' >> "$WORK/$id.inst"
        # for the uninstaller: the package ids and the first plug-in bundle on each path
        find "$ex" -name PackageInfo -exec sh -c 'for f; do tr "\n" " " < "$f"; echo; done' sh {} + 2>/dev/null |
          tee "$WORK/$id.pinfo" | grep -o '<pkg-info[^>]*' | sed -n 's/.*[[:space:]]identifier="\([^"]*\)".*/\1/p' | awk '{print "pkg\t" $0}' >> "$WORK/$id.rec"
        grep -o '<bundle [^>]*' "$WORK/$id.pinfo" | awk '{
          id = ""; path = ""
          if (match($0, / id="[^"]*"/)) id = substr($0, RSTART + 5, RLENGTH - 6)
          if (match($0, / path="[^"]*"/)) path = substr($0, RSTART + 7, RLENGTH - 8)
          n = split(path, a, "/")
          for (i = 1; i <= n; i++) if (a[i] ~ /\.(component|vst3|vst|clap|aaxplugin)$/) { if (id != "") print "bid\t" a[i] "/" id; break } }' >> "$WORK/$id.rec"
        awk -F/ '{for (i = 1; i <= NF; i++) if ($i ~ /\.(component|vst3|vst|clap|aaxplugin)$/) {print "name\t" $i; break}}' "$WORK/$id.bom" >> "$WORK/$id.rec"
      fi
      rm -rf "$ex"
    done < "$WORK/$id.pkgs"
    if [ -s "$WORK/$id.inst" ]; then
      sort -u "$WORK/$id.inst" | while IFS= read -r b; do printf 'fix %s\n' "$(squote "$b")"; done >> "$ROOTSH"
    fi
    printf 'if [ $r = 0 ]; then echo "@@ ok %s"; else echo "@@ fail %s the installer reported an error"; fi\n' "$id" "$id" >> "$ROOTSH"
  elif [ -s "$WORK/$id.bundles" ]; then
    bad=0
    while IFS= read -r b; do copy_bundle "$b" || bad=1; done < "$WORK/$id.bundles"
    if [ $bad = 0 ]; then printf '%s\n' "$id" >> "$DONE"; ok "$id"; else fail "$id" "could not copy into ~/Library/Audio/Plug-Ins"; fi
  else
    fail "$id" "no Mac installer or plug-in found in the download, get it from $page"
  fi
  rm -f "$file"
done < "$ROWS.us"

# ---- phase 2: run the installers, one password ----
if [ -s "$PKGIDS" ]; then
  NPKG="$(grep -c . "$PKGIDS")"
  if [ "$DRY" = 1 ]; then
    say "dry run: $NPKG installer(s) not run"
    while IFS= read -r id; do printf '@@ ok %s\n' "$id" >> "$ROOTLOG"; done < "$PKGIDS"
  elif [ "$GUI" = 1 ]; then
    say "Running $NPKG installer(s). macOS asks for the password once."
    osascript -e 'on run argv' \
      -e 'do shell script "/bin/sh " & quoted form of (item 1 of argv) & " > " & quoted form of (item 2 of argv) & " 2>&1" with prompt (item 3 of argv) with administrator privileges' \
      -e 'end run' -- "$ROOTSH" "$ROOTLOG" "Pro Wave wants to run $NPKG plug-in installer(s)." >/dev/null 2>"$WORK/osa.err" ||
      say "  $(cut -c1-160 "$WORK/osa.err")"
  else
    say "WARNING: sudo will now execute $NPKG .pkg installer(s) as root (and clear quarantine / ad-hoc sign unsigned bundles)."
    say "Running $NPKG installer(s). Type the Mac password if asked."
    sudo /bin/sh "$ROOTSH" > "$ROOTLOG" 2>&1 < /dev/tty || true
  fi
  while IFS= read -r id; do
    line="$(grep -E "^@@ (ok|fail) $id( |\$)" "$ROOTLOG" | head -1)"
    case "$line" in
      "@@ ok "*) r=ok ;;
      "@@ fail "*) r=fail ;;
      *) r=none ;;
    esac
    ids="$id"
    [ -f "$WORK/alias.txt" ] && ids="$id $(awk -v p="$id" '$1 == p {print $2}' "$WORK/alias.txt" | tr '\n' ' ')"
    for one in $ids; do
      [ -s "$WORK/$id.rec" ] && sort -u "$WORK/$id.rec" | while IFS="$TAB" read -r rt rv; do record "$one" "$rt" "$rv"; done
      case "$r" in
        ok) ok "$one" ;;
        fail) fail "$one" "the installer reported an error" ;;
        none) fail "$one" "the installer did not run (no password given)" ;;
      esac
    done
  done < "$PKGIDS"
fi

if [ "$GUI" != 1 ] && [ "$N_MANUAL" -gt 0 ]; then
  say ""
  say "Get these by hand:"
  awk -F"$TAB" '$5 != "auto" {printf "  %s (%s)%s  %s\n", $3, $4, ($6 != "" ? " [" $6 "]" : ""), $7}' "$ROWS"
fi
say "@@ done ok=$N_OK fail=$N_FAIL manual=$N_MANUAL"
exit 0
