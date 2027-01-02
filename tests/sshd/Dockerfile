FROM alpine:3.24@sha256:f59abe656b692d901e184be3445e084786602108599d2a51d229c0f5a48c71bf
RUN apk add --no-cache openssh-server-pam tmux bash procps fish \
    && ssh-keygen -A \
    && adduser -D -s /bin/bash dev \
    && adduser -D -s /bin/bash strict \
    && adduser -D -s /bin/bash bare \
    && adduser -D -s /usr/bin/fish fishy \
    && adduser -D -s /bin/bash secret \
    && adduser -D -s /bin/bash asked \
    && printf 'secret:throw-away test password\nasked:throw-away test password\n' | chpasswd \
    && sed -i 's/^dev:!/dev:*/; s/^strict:!/strict:*/; s/^bare:!/bare:*/; s/^fishy:!/fishy:*/' /etc/shadow \
    && mkdir /keys /bare-bin \
    && /bin/busybox --install -s /bare-bin \
    && ln -s /bin/bash /bare-bin/bash \
    && printf 'UsePAM yes\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nStrictModes no\nAuthorizedKeysFile /keys/authorized_keys\nPerSourcePenalties no\nMatch User strict\n    MaxAuthTries 1\nMatch User bare\n    SetEnv PATH=/bare-bin\nMatch User secret\n    PasswordAuthentication yes\nMatch User asked\n    KbdInteractiveAuthentication yes\n' > /etc/ssh/sshd_config
EXPOSE 22
CMD ["/usr/sbin/sshd.pam", "-D", "-e"]
