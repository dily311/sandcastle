export interface Invitation {
	conversationId: string;
	callId: string;
	expiresAt: number;
}

/** 메인 창에서 받은 전화는 수락한 방에서만 한 번 소비한다. */
export class IncomingCalls {
	ringing = $state.raw<Invitation | null>(null);
	accepted = $state.raw<Invitation | null>(null);
	active = $state(false);

	offer(invite: Invitation) {
		if (this.active || this.ringing || this.accepted || invite.expiresAt <= Date.now()) return;
		this.ringing = invite;
	}

	dismiss(id: string) {
		if (this.ringing?.callId === id) this.ringing = null;
		if (this.accepted?.callId === id) this.accepted = null;
	}

	accept(id: string) {
		if (this.ringing?.callId !== id || this.active || this.ringing.expiresAt <= Date.now()) return false;
		this.accepted = this.ringing;
		this.ringing = null;
		return true;
	}

	take(convId: string) {
		const invite = this.accepted;
		if (!invite || invite.conversationId !== convId) return;
		this.accepted = null;
		if (!this.active && invite.expiresAt > Date.now()) return invite.callId;
	}
}

export const incoming = new IncomingCalls();
