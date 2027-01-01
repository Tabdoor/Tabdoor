---
title: Tabdoor 和 Apache Guacamole，该用哪个
description: 两个都开源，都能在浏览器里打开远程桌面。一个是网关，一个是在每台机器上装 agent，其他差别大多是从这里来的。
date: 2026-12-31
category: guide
cover: gateway
---

Apache Guacamole 和 Tabdoor 看上去很像：都开源，都是打开一个浏览器标签页就能用远程桌面，自己电脑上什么也不用装。但两边的做法不一样，有些场合用 Guacamole 明显更合适。

先说明一下，Tabdoor 是我们做的，看的时候请把这点算进去。文中关于 Guacamole 的内容来自它 1.6.0 版的官方手册，写这篇时这是最新版。

## 一个是网关，一个是 agent

Guacamole 是网关。你把它装在一台服务器上，由它通过 RDP、VNC、SSH 或 telnet 去连其他机器，浏览器只和网关打交道。那些机器只要本来就开着其中一种协议，就不用再装东西，但网关得连得到它们。所以它一般和这些机器在同一个内网，或者有 VPN、隧道通进去。

Tabdoor 没有网关。每台机器上装一个 agent，由它主动连到我们的服务，或者你自己搭的那套。服务负责让浏览器和机器找到对方，之后两边尽量用 WebRTC 直连。机器不监听任何端口，也不需要和谁在同一个网络里。

比如一间办公室里有十台 Windows 服务器，RDP 都开着，那就用 Guacamole，装一次就完事。要是三家云厂商各有一台 VPS，家里还有一台电脑，用 Tabdoor 会省事些，因为它们根本不在一个网络里。

## 放在一起看

| | Guacamole | Tabdoor |
|---|---|---|
| 每台机器上要有 | RDP、VNC、SSH 或 telnet 服务 | Tabdoor 的 agent |
| 机器要开端口 | 要，对网关开放 | 不用 |
| 你要自己搭的 | 网页应用、`guacd`，通常还有数据库 | 不用搭，也可以整套自己搭 |
| 画面怎么到浏览器 | 经过网关，走 WebSocket 或 HTTP | WebRTC 直连，或者走中继 |
| SSH 终端 | 有 | 没有 |
| 会话录像 | 有 | 没有 |
| 单点登录 | LDAP、SAML、OpenID Connect、CAS | 没有 |
| 许可证 | Apache 2.0 | AGPLv3 |

## 谁能看到屏幕

Guacamole 里有个组件叫 `guacd`，RDP 或 VNC 的客户端其实是它。它登录到机器上，收到画面，再转给你的浏览器。所以网关什么都看得到，也正因为这样它才能录像。网关是你自己的，一般没什么问题，只是那台服务器要看好，它能连到其他所有机器。另外，网页应用和 `guacd` 之间默认不加密，最好放在同一台主机上，或者把中间的 TLS 打开。

Tabdoor 是从浏览器到机器全程加密。我们的服务帮忙建立连接，但手里没有密钥；中继转发的数据，它自己也读不了。反过来说，就算你想让我们在中间录像，我们也做不到。

## Tabdoor 没有的

如果你是公司 IT，缺的还挺多。没有会话录像，没有单点登录，也没有两步验证。浏览器里也开不了 SSH，只有桌面。审计要查去年三月谁在服务器上做了什么，Guacamole 可以留录像，Tabdoor 的活动记录只能告诉你谁在什么时候连过。

Guacamole 还能连任何支持 RDP 或 VNC 的机器，包括那些不让装软件的老机器。我们的 agent 要求 Windows 10 或 Server 2019 以上，Linux 要 Debian 12 或 Ubuntu 24.04 以上，而且得是 X11，Wayland 还不支持。

有些网络不让直连，这时 Tabdoor 要走中继，而在我们的服务上，中继是付费套餐才有的。

还有，Guacamole 已经做了十多年，Tabdoor 还在测试阶段。

## Guacamole 麻烦的地方

主要是搭起来费事。Guacamole 要跑几个容器，数据库得手动初始化。正式使用的话，手册强烈建议前面再放一个反向代理，HTTPS 也靠它。然后每台机器都得有能用的 RDP 或 VNC 服务。换成一台没有屏幕的 VPS，就得自己挑个桌面环境，再让它在 xrdp 或 VNC 下面跑起来。

Tabdoor 是在机器上跑一条命令。机器上没有桌面的话，安装程序可以顺便装一个，带虚拟屏幕。不过要是整套服务都自己搭，工作量就和 Guacamole 差不多了：Docker Compose、PostgreSQL、一个域名，直连不通的话还要一台 TURN 服务器。

## 速度

我们没有把两个放在一起测过，所以这里没有数字，只能说说数据怎么走。Guacamole 的流量一定经过网关，快慢很看网关放在哪。要是它挨着你的机器，离你也近，可能根本感觉不到。Tabdoor 在网络允许的时候直接连到机器，视频走 UDP，丢一个包不会让后面的都等着。这方面我们在[讲延迟的那篇](/zh/blog/why-it-feels-local/)里写得更细。

如果速度对你很重要，最好在自己的线路上两个都试试。

## 怎么选

机器都在一个网络里，RDP、VNC 或 SSH 本来就开着，或者你需要录像、需要接公司的登录系统，用 Guacamole。

机器散在不同的网络里，不想开端口，也不想多维护一台网关，或者想给一台没有桌面的 VPS 装上桌面，用 Tabdoor。

Tabdoor 2 台桌面以内免费，可以[注册](/signup)试试，代码在 [GitHub](https://github.com/Tabdoor/Tabdoor)。Guacamole 的官网是 [guacamole.apache.org](https://guacamole.apache.org/)。
