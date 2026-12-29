// The link of a pull request says which repository it is of, so its branch can be
// opened without anybody looking for either. The engine has the last word on it
// (`PullLink` in goober-worktree).

export interface PullLink {
  link: string;
  /** "acme/shop #31", as people call it. */
  name: string;
  /** "acme/shop" */
  repository: string;
}

const LINK =
  /^https:\/\/[^/\s]+\/([\w.-]+\/[\w.-]+)\/pull\/([1-9]\d{0,8})(?:[/?#]\S*)?$/;

/** Undefined for everything else. GitLab's have another way to be fetched. */
export function pullLink(text: string): PullLink | undefined {
  const link = text.trim();
  const [, repository, number] = LINK.exec(link) ?? [];
  return repository === undefined
    ? undefined
    : { link, name: `${repository} #${number}`, repository };
}
