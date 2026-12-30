#!/usr/bin/env sh
# Lets an installed LANlah replace itself with the package of a newer version.
#
#   packaging/linux/try-update.sh <package> <version>
#
# Only for computers that can be thrown away. Nobody is there who could type a password, so
# somebody else says yes.
set -eu

package=$1 version=$2
# Some systems bring the real one along, but there is nothing that could ask anybody.
rm -f /usr/bin/pkexec
printf '#!/bin/sh\nexec "$@"\n' > /usr/bin/pkexec
chmod 755 /usr/bin/pkexec
/usr/bin/lanlah --swap "$package"
case $package in
  *.rpm) now=$(rpm --query --queryformat '%{VERSION}' lanlah) ;;
  *.deb) now=$(dpkg-query --show --showformat '${Version}' lanlah) ;;
esac
test "$now" = "$version"
/usr/bin/lanlah --version
# What is no package for this system changes nothing, and it says so.
echo nonsense > "/tmp/broken.${package##*.}"
if /usr/bin/lanlah --swap "/tmp/broken.${package##*.}"; then exit 1; fi
/usr/bin/lanlah --version > /dev/null
echo "updated to $now"
