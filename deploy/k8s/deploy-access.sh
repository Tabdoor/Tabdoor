#!/usr/bin/env bash
# Let CI deploy to this cluster: creates the limited "deployer" account
# (deployer.yaml) and writes a kubeconfig for it. Run with kubectl pointing at
# your cluster (as an admin), after the first `kubectl apply -k`.
#
#   deploy/k8s/deploy-access.sh
#   gh secret set KUBE_CONFIG < tabdoor-deploy.kubeconfig && rm tabdoor-deploy.kubeconfig
#
# SERVER=https://<address>:6443 overrides the API address, if yours is one
# GitHub's runners can't reach (k3s writes 127.0.0.1).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${OUT:-tabdoor-deploy.kubeconfig}"
NS=tabdoor

if ! kubectl config current-context >/dev/null 2>&1; then
  echo "kubectl isn't connected to a cluster here. Use your cluster's kubeconfig:" >&2
  echo "  KUBECONFIG=/path/to/kubeconfig.yaml $0" >&2
  echo "or run this on the machine you deploy from." >&2
  exit 1
fi
SERVER="${SERVER:-$(kubectl config view --minify -o jsonpath='{.clusters[0].cluster.server}')}"
# ALLOW_LOCAL=1: CI's own test cluster is on this machine.
case "${ALLOW_LOCAL:-$SERVER}" in
  *://127.* | *://localhost* | *://\[::1\]*)
    echo "The API address is $SERVER, which CI can't reach." >&2
    echo "Run again with SERVER=https://<the server's public address>:6443" >&2
    exit 1
    ;;
esac

kubectl apply -f "$HERE/deployer.yaml"
token=""
for _ in $(seq 30); do
  token="$(kubectl -n $NS get secret deployer-token -o jsonpath='{.data.token}')"
  [[ -n "$token" ]] && break
  sleep 1
done
[[ -n "$token" ]] || { echo "the cluster didn't issue a token for $NS/deployer" >&2; exit 1; }
ca="$(kubectl -n $NS get secret deployer-token -o jsonpath='{.data.ca\.crt}')"

umask 077
cat >"$OUT" <<EOF
apiVersion: v1
kind: Config
clusters:
  - name: tabdoor
    cluster: { server: "$SERVER", certificate-authority-data: "$ca" }
users:
  - name: deployer
    user: { token: "$(printf %s "$token" | base64 -d)" }
contexts:
  - name: tabdoor
    context: { cluster: tabdoor, user: deployer, namespace: $NS }
current-context: tabdoor
EOF

echo
echo "Wrote $OUT (it can change Tabdoor's images: keep it secret)."
echo "Give it to CI, then delete the file:"
echo "  gh secret set KUBE_CONFIG < $OUT && rm $OUT"
