---
title: Tabdoor or Apache Guacamole: which one to use
description: Both are open source and put a remote desktop in a browser tab. One is a gateway, the other an agent on each machine, and that decides most of the rest.
date: 2026-12-31
category: guide
cover: gateway
---

Apache Guacamole and Tabdoor look alike from the outside. Both are open source, and with both you open a browser tab and get a remote desktop, with nothing to install on your side. They get there in different ways, though, and for some jobs Guacamole is clearly the better choice.

We make Tabdoor, so read this with that in mind. What we say about Guacamole comes from its manual for version 1.6.0, the latest release as we write this.

## A gateway or an agent

Guacamole is a gateway. You run it on one server, and it connects from there to your other machines over RDP, VNC, SSH or telnet. Your browser only ever talks to the gateway. The machines need nothing new as long as they already accept one of those protocols, but the gateway has to be able to reach them. In practice it sits on the same network, or has a VPN or a tunnel into it.

Tabdoor has no gateway. You install an agent on each machine, and the agent connects out to our service, or to your own copy of it. The service introduces the browser and the machine to each other, and then they try to connect directly over WebRTC. The machine doesn't listen on any port, and it doesn't need to share a network with anything else.

So ten Windows servers in one office, all with RDP turned on, is a job for Guacamole: one install and you're done. Three VPSs from three providers and a PC at home is easier with Tabdoor, because there's no network they all share.

## Side by side

| | Guacamole | Tabdoor |
|---|---|---|
| On each machine | An RDP, VNC, SSH or telnet server | The Tabdoor agent |
| Open ports on the machine | Yes, towards the gateway | None |
| What you host | The web app, `guacd` and usually a database | Nothing, or the whole service yourself |
| Way to the browser | Through the gateway, over WebSocket or HTTP | Direct over WebRTC, or through a relay |
| SSH terminal | Yes | No |
| Session recording | Yes | No |
| Single sign-on | LDAP, SAML, OpenID Connect, CAS | No |
| License | Apache 2.0 | AGPLv3 |

## Who can see the screen

In Guacamole, the part called `guacd` is the RDP or VNC client. It logs in to the machine, receives the picture and passes it on to your browser. The gateway therefore sees everything, which is also what lets it record sessions. If you run it yourself, that's usually fine, but look after that server: it can reach all the others. By default the web app talks to `guacd` unencrypted, so keep the two on one host or turn on TLS between them.

Tabdoor encrypts between the browser and the machine. Our service sets up the connection but doesn't have the key, and the relay only passes on data it can't read. That also means we couldn't record a session in the middle if you asked us to.

## What you'd miss in Tabdoor

Quite a lot, if you're an IT department. There's no session recording, no single sign-on and no two-factor login. There's no SSH in the browser either, only the desktop. If an auditor wants to know what somebody did on a server last March, Guacamole can keep a recording. Tabdoor's activity log only tells you who connected and when.

Guacamole also works with anything that speaks RDP or VNC, including old machines you aren't allowed to install software on. Our agent needs Windows 10 or Server 2019 and later, or Debian 12 or Ubuntu 24.04 and later with X11. Wayland isn't supported yet.

Some networks block direct connections. Tabdoor then needs a relay, and on our service that's part of the paid plans.

And Guacamole has been around for well over ten years. Tabdoor is in beta.

## What you'd miss in Guacamole

Mostly the setup you don't have to do. A Guacamole install is a few containers and a database that you initialise by hand, and the manual strongly recommends a reverse proxy in front of it for production, which is where HTTPS comes from. After that, every machine needs a working RDP or VNC server. On a VPS without a screen, that means picking a desktop and getting it to start under xrdp or a VNC server.

With Tabdoor you run one command on the machine. If there's no desktop on it, the installer can add one with a virtual screen. Self-hosting the whole service is more work, about as much as Guacamole: Docker Compose with PostgreSQL and a domain, and a TURN server if direct connections don't get through.

## Speed

We haven't measured the two against each other, so there's no number here. What we can say is where the data goes. Guacamole's traffic always passes through the gateway, so it depends a lot on where you put it. Next to your machines and close to you, you may not notice it at all. Tabdoor goes straight to the machine when the network allows it, and it sends video over UDP, so one lost packet doesn't hold up everything after it. We wrote more about that in [our post on latency](/blog/why-it-feels-local/).

If it matters for your work, try both on your own line.

## Which one

Use Guacamole if your machines are on one network and already run RDP, VNC or SSH, or if you need recordings or your company's login.

Use Tabdoor if they're spread over different networks, if you don't want open ports or a gateway to look after, or if you want a desktop on a VPS that doesn't have one yet.

Tabdoor is free for 2 desktops: [sign up](/signup), or get the code on [GitHub](https://github.com/Tabdoor/Tabdoor). Guacamole is at [guacamole.apache.org](https://guacamole.apache.org/).
